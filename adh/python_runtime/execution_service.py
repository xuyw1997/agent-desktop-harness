from __future__ import annotations

from pathlib import Path
from typing import Any

from adh.sdk.models import CellRequest

from .worker_manager import WorkerManager


class PythonExecutionService:
    """Transport-neutral facade; authoritative state lives behind WorkerManager/daemon."""

    def __init__(self, manager: WorkerManager | None = None):
        self._manager = manager or WorkerManager()

    def start_session(
        self,
        *,
        entry_adapter: str = "cli",
        set_current: bool = False,
    ) -> dict[str, Any]:
        return self._manager.start(entry_adapter, set_current=set_current)

    def attach_session(self, session_id: str) -> dict[str, Any]:
        return self._manager.attach(session_id)

    def run_python(
        self,
        *,
        code: str | None = None,
        file: str | Path | None = None,
        session_id: str,
        timeout_ms: int = 30_000,
        result_mode: str = "last_expression",
        entry_adapter: str = "cli",
    ) -> dict[str, Any]:
        if (code is None) == (file is None):
            raise ValueError("exactly one of code or file is required")
        source = code if code is not None else Path(file).read_text(encoding="utf-8")
        return self._manager.run(
            CellRequest(
                source,
                session_id=session_id,
                timeout_ms=timeout_ms,
                result_mode=result_mode,
                entry_adapter=entry_adapter,
            )
        )

    def reset_python(self, session_id: str) -> dict[str, Any]:
        return self._manager.reset(session_id)

    def close_session(self, session_id: str) -> dict[str, Any]:
        return self._manager.close(session_id)

    def current_session(self) -> dict[str, Any]:
        return self._manager.current()

    def list_sessions(self) -> list[dict[str, Any]]:
        return self._manager.list()

    def use_session(self, session_id: str) -> dict[str, Any]:
        return self._manager.use(session_id)
