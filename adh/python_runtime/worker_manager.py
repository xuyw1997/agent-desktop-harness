from __future__ import annotations

import hashlib
import json
import os
import queue
import threading
import time
import uuid
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Callable

from adh.ipc.windows_client import NamedPipeTransport, WindowsPipeClient
from adh.ipc.windows_locator import resolve_dev_endpoint
from adh.sdk.computer import Computer
from adh.sdk.errors import ADHError, ErrorInfo
from adh.sdk.models import CellRequest

from .worker import TrustedWorker


def _now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")


class CanonicalEventLog:
    def __init__(self, path: Path | None = None):
        if path is None:
            local = os.environ.get("LOCALAPPDATA", str(Path.cwd()))
            path = Path(os.environ.get("ADH_DATA_ROOT", Path(local) / "ADH")) / "logs" / "events-stage2.jsonl"
        self.path = path
        self.path.parent.mkdir(parents=True, exist_ok=True)
        self._lock = threading.Lock()

    def append(self, kind: str, **payload: Any) -> str:
        event_id = "evt_" + uuid.uuid4().hex
        event = {"event_id": event_id, "ts": _now(), "kind": kind, "event": kind, **payload}
        with self._lock, self.path.open("a", encoding="utf-8") as stream:
            stream.write(json.dumps(event, ensure_ascii=False, separators=(",", ":")) + "\n")
            stream.flush()
            os.fsync(stream.fileno())
        return event_id

    def contains(self, event_id: str) -> bool:
        if not self.path.is_file():
            return False
        return any(json.loads(line).get("event_id") == event_id for line in self.path.read_text(encoding="utf-8").splitlines())


class ComputerCapability:
    ACTIONS = frozenset({
        "computer.launch_app",
        "computer.click",
        "computer.type_text",
        "computer.press_key",
        "computer.scroll",
    })

    def __init__(
        self,
        computer: Computer,
        event_log: CanonicalEventLog,
        session_id: str,
        cell_id: str,
        entry_adapter: str,
    ):
        self.computer = computer
        self.event_log = event_log
        self.session_id = session_id
        self.cell_id = cell_id
        self.entry_adapter = entry_adapter
        self.completed_action_count = 0
        self.child_event_ids: list[str] = []
        self.child_action_methods: list[str] = []

    def call(self, method: str, params: dict[str, Any]) -> Any:
        if not method.startswith("computer."):
            raise ValueError("trusted worker capability only permits computer.*")
        name = method.removeprefix("computer.")
        params = dict(params)
        arguments = params.pop("__args__", [])
        try:
            result = getattr(self.computer, name)(*arguments, **params)
        except BaseException as exception:
            self.event_log.append(
                "action.error" if method in self.ACTIONS else "observe.error",
                session_id=self.session_id,
                cell_id=self.cell_id,
                actor="agent_python",
                entry_adapter=self.entry_adapter,
                execution_mode="python_cell",
                tool=name,
                source_redacted=True,
                error_type=type(exception).__name__,
            )
            raise
        child_id = self.event_log.append(
            "action.end" if method in self.ACTIONS else "observe.end",
            session_id=self.session_id,
            cell_id=self.cell_id,
            actor="agent_python",
            entry_adapter=self.entry_adapter,
            execution_mode="python_cell",
            tool=name,
            outcome={"ok": True},
        )
        self.child_event_ids.append(child_id)
        if method in self.ACTIONS:
            self.completed_action_count += 1
            self.child_action_methods.append(name)
        return result


@dataclass
class ManagedSession:
    session_id: str
    generation: int
    client: WindowsPipeClient
    computer: Computer
    worker: TrustedWorker
    execution_lock: threading.Lock = field(default_factory=threading.Lock)


ClientFactory = Callable[[], WindowsPipeClient]


class WorkerManager:
    def __init__(self, client_factory: ClientFactory | None = None, event_log: CanonicalEventLog | None = None):
        self._client_factory = client_factory or self._default_client
        if "ADH_DATA_ROOT" not in os.environ:
            local = os.environ.get("LOCALAPPDATA", str(Path.cwd()))
            os.environ["ADH_DATA_ROOT"] = str(Path(local) / "ADH")
        self.event_log = event_log or CanonicalEventLog()
        self._sessions: dict[str, ManagedSession] = {}
        self._lock = threading.Lock()

    @staticmethod
    def _default_client() -> WindowsPipeClient:
        endpoint = resolve_dev_endpoint()
        return WindowsPipeClient(NamedPipeTransport(endpoint.pipe_name), endpoint.identity)

    def start(self, entry_adapter: str = "cli") -> dict[str, Any]:
        client = self._client_factory()
        value = client.request("session.create", {"entry_adapter": entry_adapter})
        if not isinstance(value, dict):
            raise TypeError("session.create response must be an object")
        session_id = str(value["session_id"])
        generation = int(value.get("worker_generation") or 1)
        computer = Computer(client, session_id)
        managed = ManagedSession(
            session_id=session_id,
            generation=generation,
            client=client,
            computer=computer,
            worker=TrustedWorker(
                adh_version=client.identity.adh_version,
                runtime_id=client.identity.runtime_id,
                session_id=session_id,
                generation=generation,
            ),
        )
        with self._lock:
            self._sessions[session_id] = managed
        return value

    def attach(self, session_id: str) -> dict[str, Any]:
        with self._lock:
            existing = self._sessions.get(session_id)
        if existing is not None:
            return {
                "session_id": existing.session_id,
                "platform": "windows",
                "worker_generation": existing.generation,
                "status": "ready",
            }
        client = self._client_factory()
        value = client.request("session.attach", {"session_id": session_id})
        if not isinstance(value, dict):
            raise TypeError("session.attach response must be an object")
        generation = int(value.get("worker_generation") or 1)
        computer = Computer(client, session_id)
        managed = ManagedSession(
            session_id=session_id,
            generation=generation,
            client=client,
            computer=computer,
            worker=TrustedWorker(
                adh_version=client.identity.adh_version,
                runtime_id=client.identity.runtime_id,
                session_id=session_id,
                generation=generation,
            ),
        )
        with self._lock:
            self._sessions[session_id] = managed
        return value

    def run(self, request: CellRequest) -> dict[str, Any]:
        if request.session_id is None:
            raise ValueError("run requires session_id")
        managed = self._get_or_attach(request.session_id)
        if not managed.execution_lock.acquire(blocking=False):
            raise ADHError(ErrorInfo("session_busy", "Session already has a running cell.", "retry", True, {"session_id": request.session_id}))
        started = time.monotonic()
        cell_id = f"cell_{managed.generation}_{uuid.uuid4().hex}"
        capability = ComputerCapability(
            managed.computer,
            self.event_log,
            managed.session_id,
            cell_id,
            request.entry_adapter,
        )
        managed.worker.capability = capability  # type: ignore[assignment]
        self.event_log.append(
            "python.cell.start",
            session_id=managed.session_id,
            cell_id=cell_id,
            worker_generation=managed.generation,
            entry_adapter=request.entry_adapter,
            source_sha256=hashlib.sha256(request.code.encode("utf-8")).hexdigest(),
            source_length=len(request.code),
            source_redacted=True,
        )
        output: queue.Queue[dict[str, Any]] = queue.Queue(maxsize=1)

        def execute() -> None:
            output.put(managed.worker.execute(request))

        thread = threading.Thread(target=execute, daemon=True, name=f"adh-cell-{cell_id}")
        thread.start()
        thread.join(request.timeout_ms / 1000)
        try:
            if thread.is_alive():
                result = self._timeout_result(managed, request, cell_id, capability, started)
                try:
                    reset = managed.client.request("session.reset", {"session_id": managed.session_id})
                    managed.generation = int(reset["worker_generation"])
                    self._replace_worker(managed, increment=False)
                except BaseException:
                    self._replace_worker(managed)
            else:
                result = output.get_nowait()
                result["cell_id"] = cell_id
                result["worker_generation"] = managed.generation
                result["completed_action_count"] = capability.completed_action_count
                result["has_side_effects"] = capability.completed_action_count > 0
                result["partial_effects"] = result["status"] != "ok" and capability.completed_action_count > 0
                result["child_event_ids"] = capability.child_event_ids
                result["child_action_methods"] = capability.child_action_methods
                result["child_events_resolved"] = all(self.event_log.contains(item) for item in capability.child_event_ids)
            self.event_log.append(
                f"python.cell.{result['status'] if result['status'] != 'ok' else 'end'}",
                session_id=managed.session_id,
                cell_id=cell_id,
                worker_generation=result["worker_generation"],
                status=result["status"],
                completed_action_count=result["completed_action_count"],
                has_side_effects=result["has_side_effects"],
                partial_effects=result["partial_effects"],
                source_redacted=True,
            )
            return result
        finally:
            managed.execution_lock.release()

    def reset(self, session_id: str) -> dict[str, Any]:
        managed = self._get_or_attach(session_id)
        if not managed.execution_lock.acquire(blocking=False):
            raise ADHError(ErrorInfo("session_busy", "Session already has a running cell.", "retry", True, {"session_id": session_id}))
        try:
            value = managed.client.request("session.reset", {"session_id": session_id})
            if not isinstance(value, dict):
                raise TypeError("session.reset response must be an object")
            managed.generation = int(value["worker_generation"])
            self._replace_worker(managed, increment=False)
            return value
        finally:
            managed.execution_lock.release()

    def close(self, session_id: str) -> dict[str, Any]:
        managed = self._get_or_attach(session_id)
        if not managed.execution_lock.acquire(blocking=False):
            raise ADHError(ErrorInfo("session_busy", "Session already has a running cell.", "retry", True, {"session_id": session_id}))
        try:
            value = managed.client.request("session.close", {"session_id": session_id})
            if not isinstance(value, dict):
                raise TypeError("session.close response must be an object")
            with self._lock:
                self._sessions.pop(session_id, None)
            return value
        finally:
            managed.execution_lock.release()

    def _get(self, session_id: str) -> ManagedSession:
        with self._lock:
            managed = self._sessions.get(session_id)
        if managed is None:
            raise ADHError(ErrorInfo("session_not_found", f"Session {session_id} is not owned by this adapter process.", "start_session", False, {"session_id": session_id}))
        return managed

    def _get_or_attach(self, session_id: str) -> ManagedSession:
        with self._lock:
            managed = self._sessions.get(session_id)
        if managed is None:
            self.attach(session_id)
            return self._get(session_id)
        return managed

    def _replace_worker(self, managed: ManagedSession, *, increment: bool = True) -> None:
        if increment:
            managed.generation += 1
        managed.worker = TrustedWorker(
            adh_version=managed.client.identity.adh_version,
            runtime_id=managed.client.identity.runtime_id,
            session_id=managed.session_id,
            generation=managed.generation,
        )

    @staticmethod
    def _timeout_result(
        managed: ManagedSession,
        request: CellRequest,
        cell_id: str,
        capability: ComputerCapability,
        started: float,
    ) -> dict[str, Any]:
        return {
            "adh_version": managed.client.identity.adh_version,
            "runtime_id": managed.client.identity.runtime_id,
            "entry_adapter": request.entry_adapter,
            "session_id": managed.session_id,
            "worker_generation": managed.generation,
            "cell_id": cell_id,
            "status": "timeout",
            "completed_action_count": capability.completed_action_count,
            "has_side_effects": capability.completed_action_count > 0,
            "partial_effects": capability.completed_action_count > 0,
            "last_value": None,
            "emitted": [],
            "stdout": "",
            "stderr": "",
            "stdout_truncated": False,
            "stderr_truncated": False,
            "child_event_ids": capability.child_event_ids,
            "child_action_methods": capability.child_action_methods,
            "child_events_resolved": True,
            "artifacts": [],
            "duration_ms": int((time.monotonic() - started) * 1000),
            "error": {"code": "timeout", "message": "Python cell exceeded timeout.", "recovery": "reset_session", "retryable": True, "details": {"timeout_ms": request.timeout_ms}},
        }
