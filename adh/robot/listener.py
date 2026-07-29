from __future__ import annotations

import json
import os
import time
from pathlib import Path
from typing import Any


class RpaListener:
    ROBOT_LISTENER_API_VERSION = 3

    def __init__(self) -> None:
        raw_path = os.environ.get("ADH_RPA_EVENT_PATH")
        self._path = Path(raw_path).resolve() if raw_path else None
        self._run_id = os.environ.get("ADH_RPA_RUN_ID", "unknown")
        self._stack: list[str] = []
        self._suite_depth = 0
        if self._path is not None:
            self._path.parent.mkdir(parents=True, exist_ok=True)
            self._path.write_text("", encoding="utf-8")

    def _write(self, event: str, data: Any, result: Any) -> None:
        if self._path is None:
            return
        payload = {
            "schema_version": 1,
            "run_id": self._run_id,
            "event": event,
            "time_ns": time.time_ns(),
            "name": str(getattr(data, "name", "")),
            "source": None if getattr(data, "source", None) is None else str(data.source),
            "line": getattr(data, "lineno", None),
            # Robot exposes provisional SKIP/FAIL values before execution. Start
            # events must not record those as completed outcomes.
            "status": None if event.endswith(".start") else getattr(result, "status", None),
            "message": getattr(result, "message", None),
            "parent_keywords": list(self._stack),
        }
        with self._path.open("a", encoding="utf-8", newline="\n") as stream:
            stream.write(json.dumps(payload, ensure_ascii=False, sort_keys=True) + "\n")

    def start_suite(self, data: Any, result: Any) -> None:
        if self._suite_depth == 0:
            self._write("robot.run.start", data, result)
        self._suite_depth += 1
        self._write("robot.suite.start", data, result)

    def end_suite(self, data: Any, result: Any) -> None:
        self._write("robot.suite.end", data, result)
        self._suite_depth = max(0, self._suite_depth - 1)
        if self._suite_depth == 0:
            self._write("robot.run.end", data, result)

    def start_test(self, data: Any, result: Any) -> None:
        self._write("robot.task.start", data, result)

    def end_test(self, data: Any, result: Any) -> None:
        self._write("robot.task.end", data, result)

    def start_keyword(self, data: Any, result: Any) -> None:
        self._write("robot.keyword.start", data, result)
        self._stack.append(str(getattr(data, "name", "")))

    def end_keyword(self, data: Any, result: Any) -> None:
        event = "robot.keyword.error" if getattr(result, "status", None) == "FAIL" else "robot.keyword.end"
        if self._stack:
            self._stack.pop()
        self._write(event, data, result)
