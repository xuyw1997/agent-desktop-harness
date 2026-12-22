from __future__ import annotations

import json
import threading
import time
from pathlib import Path

from adh.ipc.windows_client import FakeTransport, WindowsPipeClient
from adh.python_runtime.bindings import CapabilityClient, CapabilityContext
from adh.python_runtime.cell_compiler import compile_cell
from adh.python_runtime.execution_service import PythonExecutionService
from adh.python_runtime.serializer import serialize_value
from adh.python_runtime.worker import TrustedWorker
from adh.python_runtime.worker_manager import WorkerManager
from adh.sdk.models import AppRef, CellRequest, ElementSummary, Observation, WindowRef
from adh.sdk.protocol import VersionIdentity


IDENTITY = VersionIdentity("0.1.10", "runtime-test")


class FakeExecutionDaemon:
    """Process-independent fake for the daemon-owned worker contract."""

    def __init__(self):
        self.generation = 1
        self.next_session = 1
        self.current: str | None = None
        self.workers: dict[str, TrustedWorker] = {}
        self.started_at: dict[str, str] = {}
        self.locks: dict[str, threading.Lock] = {}
        self.next_cell = 1
        self.methods: list[str] = []

    def client(self) -> WindowsPipeClient:
        return WindowsPipeClient(FakeTransport(self.handle), IDENTITY)

    def handle(self, payload: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = json.loads(payload)
        method = request["method"]
        params = request.get("params") or {}
        self.methods.append(method)
        try:
            result = self.dispatch(method, params)
            response = {"id": request["id"], "adh_version": IDENTITY.adh_version,
                        "runtime_id": IDENTITY.runtime_id, "ok": True,
                        "result": result, "error": None}
        except RuntimeError as exc:
            response = {"id": request["id"], "adh_version": IDENTITY.adh_version,
                        "runtime_id": IDENTITY.runtime_id, "ok": False, "result": None,
                        "error": {"code": str(exc), "message": str(exc), "recovery": "retry",
                                  "retryable": str(exc) == "session_busy", "details": {}}}
        return json.dumps(response).encode()

    def dispatch(self, method: str, params: dict[str, object]) -> object:
        if method == "python.session.start":
            session_id = f"session-{self.next_session}"
            self.next_session += 1
            self.workers[session_id] = self._worker(session_id)
            self.started_at[session_id] = "2026-01-01T00:00:00Z"
            self.locks[session_id] = threading.Lock()
            if params.get("set_current"):
                self.current = session_id
            return self.info(session_id)
        if method == "session.attach":
            return self.info(str(params["session_id"]))
        if method == "python.session.current":
            return {"current": None} if self.current is None else self.info(self.current)
        if method == "python.session.list":
            return [self.info(session_id) for session_id in sorted(self.workers)]
        if method == "python.session.use":
            session_id = str(params["session_id"])
            self.info(session_id)
            self.current = session_id
            return self.info(session_id)
        if method == "python.run":
            session_id = str(params.get("session_id") or self.current or "")
            if not session_id:
                started = self.dispatch("python.session.start", {"set_current": True})
                assert isinstance(started, dict)
                session_id = str(started["session_id"])
            worker = self.workers.get(session_id)
            if worker is None:
                raise RuntimeError("session_not_found")
            lock = self.locks[session_id]
            if not lock.acquire(blocking=False):
                raise RuntimeError("session_busy")
            try:
                request = CellRequest(
                    code=str(params["code"]), session_id=session_id,
                    timeout_ms=int(params.get("timeout_ms", 30_000)),
                    entry_adapter=str(params.get("entry_adapter", "cli")),
                )
                cell_id = f"cell-{self.next_cell}"
                self.next_cell += 1
                started = time.monotonic()
                result = worker.execute(request, cell_id=cell_id)
                if (time.monotonic() - started) * 1000 > request.timeout_ms:
                    self.generation += 1
                    self.workers[session_id] = self._worker(session_id)
                    result.update({"status": "timeout",
                                   "worker_generation": self.generation,
                                   "error": {"code": "timeout", "message": "timeout",
                                             "recovery": "reset_session", "retryable": True,
                                             "details": {}}})
                return result
            finally:
                lock.release()
        if method == "python.session.reset":
            session_id = str(params["session_id"])
            if not self.locks[session_id].acquire(blocking=False):
                raise RuntimeError("session_busy")
            try:
                self.generation += 1
                self.workers[session_id] = self._worker(session_id)
                return {"session_id": session_id, "status": "reset",
                        "worker_generation": self.generation}
            finally:
                self.locks[session_id].release()
        if method == "python.session.close":
            session_id = str(params["session_id"])
            if not self.locks[session_id].acquire(blocking=False):
                raise RuntimeError("session_busy")
            self.workers.pop(session_id, None)
            self.started_at.pop(session_id, None)
            self.locks.pop(session_id, None)
            if self.current == session_id:
                self.current = None
            return {"session_id": session_id, "status": "closed"}
        raise AssertionError(method)

    def info(self, session_id: str) -> dict[str, object]:
        if session_id not in self.workers:
            raise RuntimeError("session_not_found")
        return {"session_id": session_id, "platform": "windows",
                "worker_generation": self.workers[session_id].generation,
                "status": "ready", "started_at": self.started_at[session_id]}

    def _worker(self, session_id: str) -> TrustedWorker:
        return TrustedWorker(adh_version=IDENTITY.adh_version, runtime_id=IDENTITY.runtime_id,
                             session_id=session_id, generation=self.generation)


def service(daemon: FakeExecutionDaemon | None = None) -> PythonExecutionService:
    daemon = daemon or FakeExecutionDaemon()
    return PythonExecutionService(WorkerManager(daemon.client))


def test_compiler_and_serializer() -> None:
    compiled = compile_cell("value = 40\nvalue + 2")
    assert compiled.source_line_count == 2
    assert serialize_value({"path": Path("x"), "items": (1, 2)}) == {"path": "x", "items": [1, 2]}


def test_file_with_utf8_signature_executes_and_preserves_string_contents(tmp_path: Path) -> None:
    path = tmp_path / "cell.py"
    path.write_text("emit('left\ufeffright')", encoding="utf-8-sig")
    current = service()
    session = current.start_session()

    result = current.run_python(file=path, session_id=session["session_id"])

    assert result["status"] == "ok"
    assert result["emitted"] == [{"type": "json", "value": "left\ufeffright"}]


def test_whole_observation_emit_omits_elements_but_explicit_matches_serialize() -> None:
    element = ElementSummary(
        element_index=7,
        role="button",
        name="Play",
        value=None,
        bounds=None,
        states=("enabled", "visible"),
        actions=(),
    )
    observation = Observation(
        session_id="session-test",
        snapshot_id="snapshot-test",
        platform="windows",
        window=WindowRef(app="player.exe", id="window-test", title="Player", pid=42),
        screen=None,
        tree="[0] window Player\n  [7] button Play\n",
        elements=(element,),
        element_count=1,
        raw_node_count=1,
        text_truncated=False,
        artifacts=(),
        structure_stable=True,
        capture_attempts=2,
    )

    projected = serialize_value(observation)
    assert "elements" not in projected
    assert projected["elements_omitted"] is True
    assert "filter observation.elements" in projected["element_filter_hint"]
    assert projected["tree"] == observation.tree
    assert projected["capture_scope"] == "window"
    assert projected["capture_failures"] == []
    assert observation.model_dump()["elements"][0]["element_index"] == 7
    assert serialize_value([element]) == [element.model_dump()]


def test_list_apps_emit_uses_a_compact_agent_projection() -> None:
    apps = [
        AppRef(
            id="aumid:example",
            name="Example",
            platform="windows",
            is_running=False,
            pid=None,
            windows=(),
        ),
        AppRef(
            id="exe:C:/example.exe",
            name="Running",
            platform="windows",
            is_running=True,
            pid=42,
            windows=(WindowRef("exe:C:/example.exe", "window-1", "Main", 42),),
        ),
    ]

    assert serialize_value(apps) == [
        {"id": "aumid:example", "name": "Example", "is_running": False},
        {
            "id": "exe:C:/example.exe",
            "name": "Running",
            "is_running": True,
            "pid": 42,
            "windows": [{"id": "window-1", "title": "Main", "pid": 42}],
        },
    ]


def test_service_persists_globals_emit_and_lifecycle() -> None:
    current = service()
    session = current.start_session()
    first = current.run_python(code="value = 40\nemit('hello', type='text')\nemit(value + 2)", session_id=session["session_id"])
    second = current.run_python(code="value += 1\nemit(value)", session_id=session["session_id"])
    assert first["emitted"] == [
        {"type": "text", "value": "hello"},
        {"type": "json", "value": 42},
    ]
    assert second["emitted"] == [{"type": "json", "value": 41}]
    assert "last_value" not in first
    reset = current.reset_python(session["session_id"])
    assert reset["worker_generation"] == 2
    missing = current.run_python(code="emit('value' in globals())", session_id=session["session_id"])
    assert missing["emitted"] == [{"type": "json", "value": False}]
    assert current.close_session(session["session_id"])["status"] == "closed"


def test_timeout_replaces_worker_and_reports_no_false_success() -> None:
    current = service()
    session = current.start_session()
    result = current.run_python(code="import time; time.sleep(0.02)", session_id=session["session_id"], timeout_ms=1)
    assert result["status"] == "timeout"
    assert result["error"]["code"] == "timeout"
    assert result["partial_effects"] is False


def test_busy_is_immediate_and_never_queued() -> None:
    current = service()
    session = current.start_session()
    result: list[dict[str, object]] = []
    thread = threading.Thread(target=lambda: result.append(current.run_python(
        code="import time; time.sleep(0.08)", session_id=session["session_id"])))
    thread.start()
    time.sleep(0.01)
    try:
        current.run_python(code="42", session_id=session["session_id"])
    except Exception as exception:
        assert getattr(exception, "info").code == "session_busy"
    else:
        raise AssertionError("a concurrent cell must fail immediately")
    thread.join()
    assert result[0]["status"] == "ok"


def test_output_is_bounded_and_serialization_errors_are_structured() -> None:
    current = service()
    session = current.start_session()
    bounded = current.run_python(code="print('x' * 70000)", session_id=session["session_id"])
    unsupported = current.run_python(code="emit(object())", session_id=session["session_id"])
    assert bounded["stdout_truncated"] is True
    assert len(bounded["stdout"]) == 64 * 1024
    assert unsupported["status"] == "error"
    assert unsupported["error"]["code"] == "serialization_failed"


def test_worker_collects_daemon_artifacts_once_for_cell_transport() -> None:
    artifact = {
        "id": "artifact-image",
        "kind": "image",
        "media_type": "image/png",
        "path": r"C:\data\artifact-image.png",
        "size_bytes": 42,
        "sha256": None,
        "redacted": False,
        "truncated": False,
    }

    class ChildDaemon:
        def request(self, method: str, params: dict[str, object]) -> dict[str, object]:
            assert method == "python.child"
            return {
                "id": params["id"],
                "ok": True,
                "event_id": "event-observe",
                "is_action": False,
                "result": {
                    "session_id": "session-artifact",
                    "snapshot_id": "snapshot-artifact",
                    "platform": "windows",
                    "window": {"app": "notepad.exe", "id": "window-1", "title": "Notepad", "pid": 42},
                    "screen": None,
                    "tree": None,
                    "elements": [],
                    "element_count": 0,
                    "raw_node_count": 0,
                    "text_truncated": False,
                    "artifacts": [artifact, artifact],
                    "structure_stable": None,
                    "capture_attempts": 0,
                },
            }

    capability = CapabilityClient.for_daemon(
        ChildDaemon(),
        CapabilityContext("session-artifact", 1, "cell-artifact", "token"),
    )
    worker = TrustedWorker(
        adh_version=IDENTITY.adh_version,
        runtime_id=IDENTITY.runtime_id,
        session_id="session-artifact",
        generation=1,
    )
    result = worker.execute(
        CellRequest(
            "from adh.sdk.models import WindowRef\n"
            "state = computer.observe(WindowRef('notepad.exe', 'window-1', 'Notepad', 42))\n"
            "emit(state)"
        ),
        cell_id="cell-artifact",
        capability=capability,
    )
    assert result["status"] == "ok"
    assert result["artifacts"] == [artifact]


def test_worker_preserves_structured_child_error_for_compact_recovery() -> None:
    class ChildDaemon:
        def request(self, method: str, params: dict[str, object]) -> dict[str, object]:
            assert method == "python.child"
            return {
                "id": params["id"],
                "ok": False,
                "event_id": "event-app-ambiguous",
                "is_action": False,
                "result": None,
                "error": {
                    "code": "app_ambiguous",
                    "message": "Multiple installed applications matched the supplied query.",
                    "recovery": "launch_with_canonical_app_id",
                    "retryable": True,
                    "details": {
                        "query": "Microsoft",
                        "candidate_count": 12,
                        "candidates": [{"id": "aumid:one", "name": "One"}],
                        "candidates_truncated": True,
                        "retry_same_query": False,
                    },
                },
            }

    capability = CapabilityClient.for_daemon(
        ChildDaemon(),
        CapabilityContext("session-error", 1, "cell-error", "token"),
    )
    worker = TrustedWorker(
        adh_version=IDENTITY.adh_version,
        runtime_id=IDENTITY.runtime_id,
        session_id="session-error",
        generation=1,
    )
    result = worker.execute(
        CellRequest("computer.launch_app('Microsoft')"),
        cell_id="cell-error",
        capability=capability,
    )
    assert result["status"] == "error"
    assert result["error"]["code"] == "app_ambiguous"
    assert result["error"]["recovery"] == "launch_with_canonical_app_id"
    assert result["error"]["details"]["candidate_count"] == 12
    assert result["error"]["details"]["retry_same_query"] is False
    assert result["stderr"] == ""
    assert result["partial_effects"] is False


def test_separate_facades_attach_the_same_daemon_worker() -> None:
    daemon = FakeExecutionDaemon()
    first = service(daemon)
    second = service(daemon)
    session_id = first.start_session()["session_id"]
    first.run_python(code="value = 40", session_id=session_id)
    result = second.run_python(code="value += 2\nemit(value)", session_id=session_id)
    assert result["emitted"] == [{"type": "json", "value": 42}]
    assert second.reset_python(session_id)["worker_generation"] == 2
    assert second.close_session(session_id)["status"] == "closed"
    assert "python.run" in daemon.methods
