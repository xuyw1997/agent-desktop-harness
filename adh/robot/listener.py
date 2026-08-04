from __future__ import annotations

from typing import Any

from .runtime import recorder


class RpaListener:
    ROBOT_LISTENER_API_VERSION = 3

    def __init__(self) -> None:
        self._recorder = recorder()
        self._suite_depth = 0

    def _write(self, event: str, data: Any, result: Any) -> None:
        if self._recorder is None:
            return
        self._recorder.write(
            event,
            parent_event_id=self._recorder.active_keyword_id,
            name=str(getattr(data, "name", "")),
            source=None if getattr(data, "source", None) is None else str(data.source),
            line=getattr(data, "lineno", None),
            # Robot exposes provisional SKIP/FAIL values before execution. Start
            # events must not record those as completed outcomes.
            status=None if event.endswith(".start") else getattr(result, "status", None),
            message=getattr(result, "message", None),
            parent_keywords=self._recorder.keyword_names,
        )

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
            if self._recorder is not None:
                self._recorder.finalize(
                    "failed" if getattr(result, "status", None) == "FAIL" else "passed"
                )

    def start_test(self, data: Any, result: Any) -> None:
        if self._recorder is not None:
            self._recorder.begin_task(
                str(getattr(data, "name", "")),
                source=None if getattr(data, "source", None) is None else str(data.source),
                line=getattr(data, "lineno", None),
            )
        self._write("robot.task.start", data, result)

    def end_test(self, data: Any, result: Any) -> None:
        if self._recorder is not None and getattr(result, "status", None) == "FAIL":
            self._recorder.capture_failure_evidence(
                error_type="RobotTaskFailure",
                message=getattr(result, "message", None),
                task=str(getattr(data, "name", "")),
                source=None if getattr(data, "source", None) is None else str(data.source),
                line=getattr(data, "lineno", None),
            )
        self._write("robot.task.end", data, result)
        if self._recorder is not None:
            self._recorder.end_task()

    def start_keyword(self, data: Any, result: Any) -> None:
        if self._recorder is None:
            return
        self._recorder.start_keyword(
            str(getattr(data, "name", "")),
            source=None if getattr(data, "source", None) is None else str(data.source),
            line=getattr(data, "lineno", None),
            status=None,
            message=None,
        )

    def end_keyword(self, data: Any, result: Any) -> None:
        if self._recorder is None:
            return
        failed = getattr(result, "status", None) == "FAIL"
        keyword_stack = self._recorder.keyword_names
        self._recorder.end_keyword(
            str(getattr(data, "name", "")),
            failed,
            source=None if getattr(data, "source", None) is None else str(data.source),
            line=getattr(data, "lineno", None),
            status=getattr(result, "status", None),
            message=getattr(result, "message", None),
        )
        if failed:
            self._recorder.capture_failure_evidence(
                error_type="RobotKeywordFailure",
                message=getattr(result, "message", None),
                keyword=str(getattr(data, "name", "")),
                source=None if getattr(data, "source", None) is None else str(data.source),
                line=getattr(data, "lineno", None),
                keyword_stack=keyword_stack,
            )
