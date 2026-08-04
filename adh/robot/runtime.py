from __future__ import annotations

import json
import os
import threading
import uuid
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Callable

from adh import __version__


class RpaRunRecorder:
    """Process-local correlation and evidence recorder shared by listener/library."""

    def __init__(self, path: Path, run_id: str, output_dir: Path) -> None:
        self.path = path.resolve()
        self.run_id = run_id
        self.output_dir = output_dir.resolve()
        self._lock = threading.RLock()
        self._keyword_stack: list[tuple[str, str]] = []
        self.completed_action_count = 0
        self.failed_action_count = 0
        self.failure_artifacts: list[str] = []
        self.cleanup: list[dict[str, Any]] = []
        self._active_task: dict[str, Any] | None = None
        self._failure_evidence_keys: set[str] = set()
        self._failure_evidence_handler: Callable[[dict[str, Any]], None] | None = None
        self.path.parent.mkdir(parents=True, exist_ok=True)
        self.path.write_text("", encoding="utf-8")

    @property
    def active_keyword_id(self) -> str | None:
        return self._keyword_stack[-1][0] if self._keyword_stack else None

    @property
    def keyword_names(self) -> list[str]:
        return [name for _, name in self._keyword_stack]

    @property
    def failure_context(self) -> dict[str, Any]:
        context = dict(self._active_task or {})
        context["keyword_stack"] = self.keyword_names
        return context

    def begin_task(
        self,
        name: str,
        *,
        source: str | None = None,
        line: int | None = None,
    ) -> None:
        self._active_task = {"task": name, "task_source": source, "task_line": line}

    def end_task(self) -> None:
        self._active_task = None

    def set_failure_evidence_handler(
        self, handler: Callable[[dict[str, Any]], None]
    ) -> None:
        self._failure_evidence_handler = handler

    def _failure_evidence_key(self) -> str:
        if self._active_task is None:
            return "__run__"
        return "|".join(
            str(self._active_task.get(name) or "")
            for name in ("task_source", "task_line", "task")
        )

    def claim_failure_evidence(self) -> bool:
        key = self._failure_evidence_key()
        with self._lock:
            if key in self._failure_evidence_keys:
                return False
            self._failure_evidence_keys.add(key)
        return True

    def capture_failure_evidence(self, **context: Any) -> bool:
        handler = self._failure_evidence_handler
        if handler is None or not self.claim_failure_evidence():
            return False
        payload = {**self.failure_context, **context}
        try:
            handler(payload)
        except Exception as error:  # evidence must not replace the Robot failure
            self.write(
                "robot.evidence.error",
                parent_event_id=self.active_keyword_id,
                error_type=type(error).__name__,
                message=str(error),
            )
        return True

    def write(
        self,
        event: str,
        *,
        parent_event_id: str | None = None,
        event_id: str | None = None,
        **fields: Any,
    ) -> str:
        identifier = event_id or f"rpa-event-{uuid.uuid4()}"
        artifacts = fields.pop("artifacts", [])
        session_id = fields.pop("session_id", None)
        payload = {
            "adh_version": os.environ.get("ADH_RPA_ADH_VERSION", __version__),
            "runtime_id": os.environ.get("ADH_RPA_RUNTIME_ID", "adh-rpa-local"),
            "run_id": self.run_id,
            "execution_id": self.run_id,
            "event_id": identifier,
            "session_id": session_id,
            "timestamp": datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace(
                "+00:00", "Z"
            ),
            "kind": event,
            # Retained during the schema transition for older local consumers.
            "event": event,
            "actor": "robot",
            "entry_adapter": "robot",
            "cell_id": None,
            "parent_event_id": parent_event_id,
            "payload": fields,
            "artifacts": artifacts,
        }
        with self._lock:
            with self.path.open("a", encoding="utf-8", newline="\n") as stream:
                stream.write(json.dumps(payload, ensure_ascii=False, sort_keys=True) + "\n")
        return identifier

    def start_keyword(self, name: str, **fields: Any) -> str:
        event_id = self.write(
            "robot.keyword.start",
            parent_event_id=self.active_keyword_id,
            name=name,
            parent_keywords=self.keyword_names,
            **fields,
        )
        self._keyword_stack.append((event_id, name))
        return event_id

    def end_keyword(self, name: str, failed: bool, **fields: Any) -> str:
        keyword_id = self.active_keyword_id
        if self._keyword_stack:
            self._keyword_stack.pop()
        return self.write(
            "robot.keyword.error" if failed else "robot.keyword.end",
            parent_event_id=keyword_id,
            name=name,
            parent_keywords=self.keyword_names,
            **fields,
        )

    def start_action(self, name: str, **fields: Any) -> str:
        return self.write(
            "action.start",
            parent_event_id=self.active_keyword_id,
            name=name,
            parent_keywords=self.keyword_names,
            **fields,
        )

    def end_action(self, action_id: str, name: str, failed: bool, **fields: Any) -> str:
        if failed:
            self.failed_action_count += 1
        else:
            self.completed_action_count += 1
        return self.write(
            "action.error" if failed else "action.end",
            parent_event_id=action_id,
            name=name,
            parent_keywords=self.keyword_names,
            **fields,
        )

    def record_failure_artifact(self, path: Path) -> None:
        value = str(path.resolve())
        if value not in self.failure_artifacts:
            self.failure_artifacts.append(value)
            suffix = path.suffix.casefold()
            kind = "image" if suffix in {".bmp", ".png", ".jpg", ".jpeg"} else "file"
            media_type = {
                ".bmp": "image/bmp",
                ".png": "image/png",
                ".jpg": "image/jpeg",
                ".jpeg": "image/jpeg",
                ".json": "application/json",
                ".txt": "text/plain",
            }.get(suffix, "application/octet-stream")
            self.write(
                "artifact.created",
                parent_event_id=self.active_keyword_id,
                artifacts=[{
                    "id": f"rpa-artifact-{uuid.uuid4()}",
                    "kind": kind,
                    "media_type": media_type,
                    "path": value,
                    "redacted": False,
                    "truncated": False,
                }],
            )

    def record_cleanup(self, *, window_id: str | int, status: str, message: str | None = None) -> None:
        item = {"window_id": window_id, "status": status}
        if message:
            item["message"] = message
        self.cleanup.append(item)
        self.write("robot.cleanup.window", window_id=window_id, status=status, message=message)

    def finalize(self, status: str) -> None:
        self.write(
            "robot.run.summary",
            status=status,
            completed_action_count=self.completed_action_count,
            failed_action_count=self.failed_action_count,
            has_side_effects=self.completed_action_count > 0,
            partial_effects=status == "failed" and self.completed_action_count > 0,
            cleanup=self.cleanup,
        )


_RECORDER: RpaRunRecorder | None = None


def recorder() -> RpaRunRecorder | None:
    global _RECORDER
    if _RECORDER is not None:
        return _RECORDER
    raw_path = os.environ.get("ADH_RPA_EVENT_PATH")
    raw_output = os.environ.get("ADH_RPA_OUTPUT_DIR")
    if not raw_path or not raw_output:
        return None
    _RECORDER = RpaRunRecorder(
        Path(raw_path),
        os.environ.get("ADH_RPA_RUN_ID", "unknown"),
        Path(raw_output),
    )
    return _RECORDER
