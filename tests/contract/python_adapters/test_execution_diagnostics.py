from __future__ import annotations

import json
from pathlib import Path

from adh.execution_diagnostics import diagnostics_for_cell, diagnostics_for_rpa


def _write_events(path: Path, events: list[dict[str, object]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        "".join(json.dumps(event) + "\n" for event in events),
        encoding="utf-8",
    )


def test_cell_diagnostics_include_causal_actions_between_cell_boundaries(
    tmp_path: Path, monkeypatch
) -> None:
    monkeypatch.setenv("ADH_DATA_ROOT", str(tmp_path))
    path = tmp_path / "logs" / "events-stage2.jsonl"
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
        "action-failed",
        "cell-error",
    ]
    assert diagnostics["artifacts"] == [
        {"id": "tree-1", "kind": "tree", "path": "tree.json"}
    ]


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
