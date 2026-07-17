from __future__ import annotations

from pathlib import Path
from typing import Any

from adh.python_runtime import PythonExecutionService


class PythonSession:
    """Process-local SDK handle for a daemon-owned ADH session."""

    def __init__(self, service: PythonExecutionService | None = None, session_id: str | None = None):
        self.service = service or PythonExecutionService()
        if session_id is None:
            self.info = self.service.start_session(entry_adapter="cli")
        else:
            self.info = self.service.attach_session(session_id)
        self.session_id = str(self.info["session_id"])
        self.closed = False

    def run_python(
        self,
        *,
        code: str | None = None,
        file: str | Path | None = None,
        timeout_ms: int = 30_000,
        result_mode: str = "last_expression",
    ) -> dict[str, Any]:
        if self.closed:
            raise RuntimeError("PythonSession is closed")
        return self.service.run_python(
            code=code,
            file=file,
            session_id=self.session_id,
            timeout_ms=timeout_ms,
            result_mode=result_mode,
            entry_adapter="cli",
        )

    def reset_python(self) -> dict[str, Any]:
        return self.service.reset_python(self.session_id)

    def close(self) -> dict[str, Any]:
        if self.closed:
            return {"session_id": self.session_id, "status": "closed"}
        value = self.service.close_session(self.session_id)
        self.closed = True
        return value

    def __enter__(self) -> "PythonSession":
        return self

    def __exit__(self, *_: object) -> None:
        self.close()


def start_session() -> PythonSession:
    return PythonSession()


__all__ = ["PythonSession", "start_session"]
