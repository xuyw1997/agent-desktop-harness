from __future__ import annotations

import json
import os
import threading
import uuid
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Callable

from adh.ipc.windows_client import NamedPipeTransport, WindowsPipeClient
from adh.ipc.windows_locator import resolve_dev_endpoint
from adh.sdk.models import CellRequest


def _now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")


class CanonicalEventLog:
    """Legacy test helper; canonical production cell events are daemon-owned."""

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


ClientFactory = Callable[[], WindowsPipeClient]


class WorkerManager:
    """Stateless adapter facade over the daemon-owned session and worker registry."""

    def __init__(
        self,
        client_factory: ClientFactory | None = None,
        event_log: CanonicalEventLog | None = None,
    ):
        self._client_factory = client_factory or self._default_client
        # Kept only for source compatibility with contract helpers. Production
        # execution never writes canonical events from the adapter process.
        self.event_log = event_log

    @staticmethod
    def _default_client() -> WindowsPipeClient:
        endpoint = resolve_dev_endpoint()
        return WindowsPipeClient(NamedPipeTransport(endpoint.pipe_name), endpoint.identity)

    def start(self, entry_adapter: str = "cli", *, set_current: bool = False) -> dict[str, Any]:
        return self._object(self._client_factory().request(
            "python.session.start",
            {"entry_adapter": entry_adapter, "set_current": set_current},
        ))

    def attach(self, session_id: str) -> dict[str, Any]:
        return self._object(self._client_factory().request(
            "session.attach", {"session_id": session_id}
        ))

    def current(self) -> dict[str, Any]:
        return self._object(self._client_factory().request("python.session.current"))

    def list(self) -> list[dict[str, Any]]:
        value = self._client_factory().request("python.session.list")
        if not isinstance(value, list):
            raise TypeError("python.session.list response must be an array")
        return [self._object(item) for item in value]

    def use(self, session_id: str) -> dict[str, Any]:
        return self._object(self._client_factory().request(
            "python.session.use", {"session_id": session_id}
        ))

    def run(self, request: CellRequest) -> dict[str, Any]:
        return self._object(self._client_factory().request(
            "python.run",
            request.model_dump(),
            timeout_ms=request.timeout_ms + 5_000,
        ))

    def reset(self, session_id: str) -> dict[str, Any]:
        return self._object(self._client_factory().request(
            "python.session.reset", {"session_id": session_id}
        ))

    def close(self, session_id: str) -> dict[str, Any]:
        return self._object(self._client_factory().request(
            "python.session.close", {"session_id": session_id}
        ))

    @staticmethod
    def _object(value: Any) -> dict[str, Any]:
        if not isinstance(value, dict):
            raise TypeError("daemon execution response must be an object")
        return value
