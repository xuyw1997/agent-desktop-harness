from __future__ import annotations

import json
import os
import threading
import time
import uuid
from pathlib import Path
from typing import Any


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
        self.path.parent.mkdir(parents=True, exist_ok=True)
        self.path.write_text("", encoding="utf-8")

    @property
    def active_keyword_id(self) -> str | None:
        return self._keyword_stack[-1][0] if self._keyword_stack else None

    @property
    def keyword_names(self) -> list[str]:
        return [name for _, name in self._keyword_stack]

    def write(
        self,
        event: str,
        *,
        parent_event_id: str | None = None,
        event_id: str | None = None,
        **fields: Any,
    ) -> str:
        identifier = event_id or f"rpa-event-{uuid.uuid4()}"
        payload = {
            "schema_version": 2,
            "run_id": self.run_id,
            "event_id": identifier,
            "parent_event_id": parent_event_id,
            "event": event,
            "time_ns": time.time_ns(),
            **fields,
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
            "robot.action.start",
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
            "robot.action.error" if failed else "robot.action.end",
            parent_event_id=action_id,
            name=name,
            parent_keywords=self.keyword_names,
            **fields,
        )

    def record_failure_artifact(self, path: Path) -> None:
        value = str(path.resolve())
        if value not in self.failure_artifacts:
            self.failure_artifacts.append(value)

    def record_cleanup(self, *, window_id: str | int, status: str, message: str | None = None) -> None:
        item = {"window_id": window_id, "status": status}
        if message:
            item["message"] = message
        self.cleanup.append(item)
        self.write("robot.cleanup.window", window_id=window_id, status=status, message=message)

    def finalize(self, status: str) -> None:
        evidence_path = self.output_dir / "adh-rpa-evidence.json"
        evidence_path.write_text(
            json.dumps(
                {
                    "schema_version": 1,
                    "run_id": self.run_id,
                    "status": status,
                    "completed_action_count": self.completed_action_count,
                    "failed_action_count": self.failed_action_count,
                    "has_side_effects": self.completed_action_count > 0,
                    "partial_effects": status == "failed" and self.completed_action_count > 0,
                    "failure_artifacts": self.failure_artifacts,
                    "cleanup": self.cleanup,
                },
                ensure_ascii=False,
                indent=2,
                sort_keys=True,
            )
            + "\n",
            encoding="utf-8",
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
