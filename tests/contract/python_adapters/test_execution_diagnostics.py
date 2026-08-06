from __future__ import annotations

import json
from datetime import datetime, timezone
from pathlib import Path

from adh.execution_diagnostics import (
    diagnostics_for_cell,
    diagnostics_for_rpa,
    partitioned_event_log_path,
)


def _write_events(path: Path, events: list[dict[str, object]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        "".join(json.dumps(event) + "\n" for event in events),
        encoding="utf-8",
    )


def test_partitioned_event_log_path_uses_utc_calendar_components(tmp_path: Path) -> None:
    path = partitioned_event_log_path(
        tmp_path,
        datetime(2026, 8, 4, 23, 59, 58, tzinfo=timezone.utc),
    )

    assert path == tmp_path / "2026" / "08" / "04" / "events-20260804.jsonl"


def test_cell_diagnostics_include_causal_actions_between_cell_boundaries(
    tmp_path: Path, monkeypatch
) -> None:
    monkeypatch.setenv("ADH_DATA_ROOT", str(tmp_path))
    path = tmp_path / "logs" / "events" / "2026" / "08" / "04" / "events-20260804.jsonl"
    _write_events(
        path,
        [
            {"event_id": "other", "kind": "action.error", "session_id": "other"},
            {
                "event_id": "cell-start",
                "kind": "python.cell.start",
                "session_id": "session-1",
                "cell_id": "cell-1",
            },
            {
                "event_id": "action-ok",
                "kind": "action.end",
                "session_id": "session-1",
                "payload": {"method": "click"},
            },
            {
                "event_id": "observation",
                "kind": "observe",
                "session_id": "session-1",
                "snapshot_id": "snapshot-1",
                "artifacts": [{"id": "shot-1", "kind": "image", "path": "shot.bmp"}],
            },
            {
                "event_id": "action-failed",
                "kind": "action.error",
                "session_id": "session-1",
                "payload": {"method": "type_text", "error": {"code": "stale_element"}},
                "artifacts": [{"id": "tree-1", "kind": "tree", "path": "tree.json"}],
            },
            {
                "event_id": "cell-error",
                "kind": "python.cell.error",
                "session_id": "session-1",
                "cell_id": "cell-1",
            },
        ],
    )

    diagnostics = diagnostics_for_cell({"session_id": "session-1", "cell_id": "cell-1"})

    assert diagnostics["execution_id"] == "cell-1"
    assert diagnostics["failure_event_id"] == "cell-error"
    assert [event["event_id"] for event in diagnostics["event_excerpt"]] == [
        "action-ok",
        "observation",
        "action-failed",
        "cell-error",
    ]
    assert "execution_id" not in diagnostics["event_excerpt"][0]
    assert diagnostics["event_excerpt"][2] == {
        "event_id": "action-failed",
        "kind": "action.error",
        "session_id": "session-1",
        "payload": {"method": "type_text", "error": {"code": "stale_element"}},
        "artifacts": [{"id": "tree-1", "kind": "tree", "path": "tree.json"}],
    }
    assert diagnostics["artifacts"] == [
        {"id": "shot-1", "kind": "image", "path": "shot.bmp"},
        {"id": "tree-1", "kind": "tree", "path": "tree.json"},
    ]
    assert diagnostics["log_ref"]["path"] == str(path.resolve())


def test_cell_diagnostics_follow_an_execution_across_utc_partitions(
    tmp_path: Path, monkeypatch
) -> None:
    monkeypatch.setenv("ADH_DATA_ROOT", str(tmp_path))
    first = tmp_path / "logs" / "events" / "2026" / "08" / "04" / "events-20260804.jsonl"
    second = tmp_path / "logs" / "events" / "2026" / "08" / "05" / "events-20260805.jsonl"
    _write_events(first, [{
        "event_id": "cell-start",
        "kind": "python.cell.start",
        "session_id": "session-1",
        "cell_id": "cell-1",
    }])
    _write_events(second, [{
        "event_id": "cell-error",
        "kind": "python.cell.error",
        "session_id": "session-1",
        "cell_id": "cell-1",
    }])

    diagnostics = diagnostics_for_cell({"session_id": "session-1", "cell_id": "cell-1"})

    assert [event["event_id"] for event in diagnostics["event_excerpt"]] == ["cell-error"]
    assert diagnostics["log_ref"] == {
        "kind": "jsonl_segments",
        "media_type": "application/x-ndjson",
        "paths": [str(first.resolve()), str(second.resolve())],
    }


def test_rpa_diagnostics_use_the_same_contract_for_the_portable_log(
    tmp_path: Path,
) -> None:
    output = tmp_path / "out"
    path = output / "adh-rpa-events.jsonl"
    _write_events(
        path,
        [
            {
                "event_id": "keyword",
                "kind": "robot.keyword.start",
                "execution_id": "run-1",
            },
            {
                "event_id": "failure",
                "kind": "robot.keyword.error",
                "execution_id": "run-1",
                "parent_event_id": "keyword",
                "artifacts": [{"id": "shot", "kind": "image", "path": "failure.bmp"}],
            },
        ],
    )

    diagnostics = diagnostics_for_rpa(output, "run-1")

    assert diagnostics["execution_id"] == "run-1"
    assert diagnostics["failure_event_id"] == "failure"
    assert [event["event_id"] for event in diagnostics["event_excerpt"]] == [
        "keyword",
        "failure",
    ]
    assert diagnostics["artifacts"][0]["id"] == "shot"


def test_rpa_diagnostics_surface_handled_deep_failure_before_generic_terminal_error(
    tmp_path: Path,
) -> None:
    output = tmp_path / "out"
    path = output / "adh-rpa-events.jsonl"
    evidence = str((output / "failure-evidence" / "observation.json").resolve())
    _write_events(
        path,
        [
            {
                "event_id": "task-start",
                "kind": "robot.task.start",
                "execution_id": "run-1",
            },
            {
                "event_id": "retry-start",
                "kind": "robot.keyword.start",
                "execution_id": "run-1",
            },
            {
                "event_id": "probe-start",
                "kind": "robot.keyword.start",
                "execution_id": "run-1",
                "parent_event_id": "retry-start",
            },
            {
                "event_id": "probe-error",
                "kind": "robot.keyword.error",
                "execution_id": "run-1",
                "parent_event_id": "probe-start",
                "payload": {
                    "name": "Get Table Rows",
                    "message": "Expected four visible table rows, found 0",
                    "parent_keywords": ["Ensure Ready", "Wait Until Keyword Succeeds"],
                },
            },
            {
                "event_id": "artifact",
                "kind": "artifact.created",
                "execution_id": "run-1",
                "parent_event_id": "probe-start",
                "artifacts": [{"id": "observation", "kind": "file", "path": evidence}],
            },
            {
                "event_id": "evidence",
                "kind": "robot.failure.evidence",
                "execution_id": "run-1",
                "parent_event_id": "probe-start",
                "payload": {"keyword": "Get Table Rows"},
                "artifacts": [
                    {"id": "failure-observation", "kind": "file", "path": evidence}
                ],
            },
            {
                "event_id": "retry-end",
                "kind": "robot.keyword.end",
                "execution_id": "run-1",
                "parent_event_id": "retry-start",
                "payload": {"status": "PASS"},
            },
            {
                "event_id": "terminal-start",
                "kind": "robot.keyword.start",
                "execution_id": "run-1",
            },
            {
                "event_id": "terminal-error",
                "kind": "robot.keyword.error",
                "execution_id": "run-1",
                "parent_event_id": "terminal-start",
                "payload": {
                    "name": "Ensure Initial Table Ready",
                    "message": "Challenge table did not populate after page refresh retries",
                    "parent_keywords": [],
                },
            },
            {
                "event_id": "task-end",
                "kind": "robot.task.end",
                "execution_id": "run-1",
                "payload": {"status": "FAIL"},
            },
            {
                "event_id": "summary",
                "kind": "robot.run.summary",
                "execution_id": "run-1",
                "payload": {"status": "failed"},
            },
        ],
    )

    diagnostics = diagnostics_for_rpa(output, "run-1")

    assert diagnostics["failure_event_id"] == "terminal-error"
    event_ids = [event["event_id"] for event in diagnostics["event_excerpt"]]
    assert "probe-error" in event_ids
    assert "artifact" in event_ids
    assert "evidence" in event_ids
    assert "terminal-start" in event_ids
    assert "terminal-error" in event_ids
    assert "task-end" in event_ids
    assert {item["path"] for item in diagnostics["artifacts"]} == {evidence}


def test_handled_rpa_failure_does_not_become_terminal_failure_id(tmp_path: Path) -> None:
    output = tmp_path / "out"
    _write_events(
        output / "adh-rpa-events.jsonl",
        [
            {
                "event_id": "handled",
                "kind": "robot.keyword.error",
                "execution_id": "run-1",
                "payload": {"message": "handled by Robot control flow"},
            },
            {
                "event_id": "summary",
                "kind": "robot.run.summary",
                "execution_id": "run-1",
                "payload": {"status": "passed"},
            },
        ],
    )

    diagnostics = diagnostics_for_rpa(output, "run-1")

    assert "failure_event_id" not in diagnostics
