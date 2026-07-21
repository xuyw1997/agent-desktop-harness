from __future__ import annotations

import json
import threading
import time
from pathlib import Path

from adh.ipc.windows_client import FakeTransport, WindowsPipeClient
from adh.python_runtime.cell_compiler import compile_cell
from adh.python_runtime.execution_service import PythonExecutionService
from adh.python_runtime.serializer import serialize_value
from adh.python_runtime.worker import TrustedWorker
from adh.python_runtime.worker_manager import WorkerManager
from adh.sdk.models import CellRequest
from adh.sdk.protocol import VersionIdentity


IDENTITY = VersionIdentity("0.1.0", "runtime-test")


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
                    result_mode=str(params.get("result_mode", "last_expression")),
                    entry_adapter=str(params.get("entry_adapter", "cli")),
                )
                cell_id = f"cell-{self.next_cell}"
                self.next_cell += 1
                started = time.monotonic()
                result = worker.execute(request, cell_id=cell_id)
                if (time.monotonic() - started) * 1000 > request.timeout_ms:
                    self.generation += 1
                    self.workers[session_id] = self._worker(session_id)
                    result.update({"status": "timeout", "last_value": None,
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


def service(tmp_path: Path, daemon: FakeExecutionDaemon | None = None) -> PythonExecutionService:
    del tmp_path
    daemon = daemon or FakeExecutionDaemon()
    return PythonExecutionService(WorkerManager(daemon.client))


def test_compiler_last_expression_span_and_serializer() -> None:
    compiled = compile_cell("value = 40\nvalue + 2")
    assert compiled.last_expression_span == (2, 0, 2, 9)
    assert serialize_value({"path": Path("x"), "items": (1, 2)}) == {"path": "x", "items": [1, 2]}


def test_service_persists_globals_emit_and_lifecycle(tmp_path: Path) -> None:
    current = service(tmp_path)
    session = current.start_session()
    first = current.run_python(code="value = 40\nemit('hello', type='text')\nvalue + 2", session_id=session["session_id"])
    second = current.run_python(code="value += 1\nvalue", session_id=session["session_id"])
    assert first["last_value"] == 42
    assert first["emitted"] == [{"type": "text", "value": "hello"}]
    assert second["last_value"] == 41
    reset = current.reset_python(session["session_id"])
    assert reset["worker_generation"] == 2
    missing = current.run_python(code="'value' in globals()", session_id=session["session_id"])
    assert missing["last_value"] is False
    assert current.close_session(session["session_id"])["status"] == "closed"


def test_timeout_replaces_worker_and_reports_no_false_success(tmp_path: Path) -> None:
    current = service(tmp_path)
    session = current.start_session()
    result = current.run_python(code="import time; time.sleep(0.02)", session_id=session["session_id"], timeout_ms=1)
    assert result["status"] == "timeout"
    assert result["error"]["code"] == "timeout"
    assert result["partial_effects"] is False


def test_busy_is_immediate_and_never_queued(tmp_path: Path) -> None:
    current = service(tmp_path)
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


def test_output_is_bounded_and_serialization_errors_are_structured(tmp_path: Path) -> None:
    current = service(tmp_path)
    session = current.start_session()
    bounded = current.run_python(code="print('x' * 70000)", session_id=session["session_id"])
    unsupported = current.run_python(code="object()", session_id=session["session_id"])
    assert bounded["stdout_truncated"] is True
    assert len(bounded["stdout"]) == 64 * 1024
    assert unsupported["status"] == "error"
    assert unsupported["error"]["code"] == "serialization_failed"


def test_separate_facades_attach_the_same_daemon_worker(tmp_path: Path) -> None:
    daemon = FakeExecutionDaemon()
    first = service(tmp_path, daemon)
    second = service(tmp_path, daemon)
    session_id = first.start_session()["session_id"]
    first.run_python(code="value = 40", session_id=session_id)
    result = second.run_python(code="value += 2\nvalue", session_id=session_id)
    assert result["last_value"] == 42
    assert second.reset_python(session_id)["worker_generation"] == 2
    assert second.close_session(session_id)["status"] == "closed"
    assert "python.run" in daemon.methods
