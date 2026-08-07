from __future__ import annotations

import json
from pathlib import Path

from adh.cli import build_parser
from adh.mcp.server import TOOL_NAMES
from adh.rpa import init_rpa_workspace, run_robot, validate_robot


ROOT = Path(__file__).resolve().parents[3]


def test_rpa_cli_exposes_agent_authoring_init_not_session_draft() -> None:
    parser = build_parser()
    args = parser.parse_args(
        ["rpa", "init", "--out", "tasks/example", "--name", "example"]
    )

    assert args.rpa_command == "init"
    assert args.name == "example"


def test_cli_and_mcp_expose_the_same_rpa_init_validate_and_run_capabilities() -> None:
    parser = build_parser()
    execution_commands = {
        "start_session",
        "run_python",
        "reset_python",
        "close_session",
    }

    assert execution_commands < set(TOOL_NAMES)
    assert set(TOOL_NAMES) - execution_commands == {
        "init_rpa",
        "validate_rpa",
        "run_rpa",
        "read_log_events",
    }
    for command in execution_commands:
        argv = [command]
        if command == "run_python":
            argv += ["--code", "6 * 7"]
        assert parser.parse_args(argv).command == command
    choices = parser._subparsers._group_actions[0].choices
    assert "dev" not in choices
    assert "python" not in choices
    rpa_choices = choices["rpa"]._subparsers._group_actions[0].choices
    assert set(rpa_choices) == {"init", "validate", "run"}
    assert "package" not in rpa_choices

    for command in ("validate", "run"):
        selected = parser.parse_args([
            "rpa",
            command,
            "tasks/invoice.robot",
            "--task",
            "Single Invoice Smoke",
            "--include-tag",
            "smoke",
            "--include",
            "critical",
            "--exclude-tag",
            "slow",
        ])
        assert selected.task == "Single Invoice Smoke"
        assert selected.include_tags == ["smoke", "critical"]
        assert selected.exclude_tags == ["slow"]


def test_init_creates_neutral_agent_authored_workspace(tmp_path: Path) -> None:
    workspace = tmp_path / "invoice"

    result = init_rpa_workspace(workspace, "invoice")

    assert result["ok"] is True
    assert result["business_steps_generated"] is False
    assert {path.name for path in workspace.iterdir()} == {
        "README.md",
        "defaults.yaml",
        "task.robot",
        "testdata",
        "variables.schema.json",
    }
    source = (workspace / "task.robot").read_text(encoding="utf-8")
    assert "Agent: write" in source
    assert "Click" not in source
    assert "Type Text" not in source
    assert "session" not in source.casefold()


def test_init_refuses_to_overwrite_agent_source(tmp_path: Path) -> None:
    workspace = tmp_path / "invoice"
    workspace.mkdir()
    (workspace / "task.robot").write_text("agent source", encoding="utf-8")

    result = init_rpa_workspace(workspace, "invoice")

    assert result == {
        "ok": False,
        "error": "workspace_not_empty",
        "out": str(workspace.resolve()),
    }
    assert (workspace / "task.robot").read_text(encoding="utf-8") == "agent source"


def test_validator_rejects_ephemeral_references(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Tasks ***\nUnsafe\n    Click Element    snapshot_id=snap_1    element_index=2\n",
        encoding="utf-8",
    )

    result = validate_robot(source)

    assert result["ok"] is False
    assert result["source_author"] == "agent"
    assert result["issues"] == ["ephemeral_element_reference:task.robot"]


def test_agent_authored_robot_can_run_and_emit_standard_artifacts(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Tasks ***\nAgent Authored\n    Log    hello from agent source\n",
        encoding="utf-8",
    )

    result = run_robot(source, output_dir=tmp_path / "out", output_root=tmp_path)

    assert result["ok"] is True
    assert result["source_author"] == "agent"
    assert set(result["artifacts"]) == {
        "output.xml",
        "log.html",
        "report.html",
        "adh-rpa-events.jsonl",
        "adh-rpa-run.json",
    }
    run_output = Path(result["output_dir"])
    assert run_output.parents[3] == tmp_path / "out"
    assert run_output.name.endswith(result["run_id"])
    events = (run_output / "adh-rpa-events.jsonl").read_text(encoding="utf-8")
    assert "robot.run.start" in events
    assert "robot.run.end" in events
    assert "robot.task.start" in events
    assert "robot.task.end" in events
    parsed = [json.loads(line) for line in events.splitlines()]
    assert all(
        event["payload"]["status"] is None
        for event in parsed
        if event["kind"].endswith(".start")
    )
    assert all(event["event_id"].startswith("rpa-event-") for event in parsed)
    assert all(event["execution_id"] == result["run_id"] for event in parsed)
    assert all(event["actor"] == "robot" for event in parsed)


def test_repeated_runs_under_one_output_base_use_distinct_time_partitions(
    tmp_path: Path,
) -> None:
    source = tmp_path / "task.robot"
    source.write_text("*** Tasks ***\nSmoke\n    Log    hello\n", encoding="utf-8")
    output_base = tmp_path / "runs"

    first = run_robot(source, output_dir=output_base, output_root=tmp_path)
    second = run_robot(source, output_dir=output_base, output_root=tmp_path)

    first_dir = Path(first["output_dir"])
    second_dir = Path(second["output_dir"])
    assert first["ok"] is True
    assert second["ok"] is True
    assert first["output_base"] == second["output_base"] == str(output_base.resolve())
    assert first_dir != second_dir
    assert first_dir.parents[3] == second_dir.parents[3] == output_base
    assert (first_dir / "adh-rpa-events.jsonl").is_file()
    assert (second_dir / "adh-rpa-events.jsonl").is_file()
    assert first["started_at"].endswith("Z")
    assert second["finished_at"].endswith("Z")


def test_selected_task_and_tags_drive_dry_run_execution_and_run_report(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Tasks ***\n"
        "Single Invoice Smoke\n"
        "    [Tags]    smoke    critical\n"
        "    Log    selected smoke ran\n\n"
        "Full Batch Must Not Run\n"
        "    [Tags]    regression    slow\n"
        "    Fail    full batch was not filtered\n",
        encoding="utf-8",
    )
    selection = {
        "task": "Single Invoice Smoke",
        "include_tags": ["smoke", "critical"],
        "exclude_tags": ["slow"],
    }

    validation = validate_robot(
        source,
        task=" Single Invoice Smoke ",
        include_tags=("smoke", "critical", "smoke"),
        exclude_tags=("slow",),
    )

    assert validation["ok"] is True
    assert validation["selection"] == selection

    output = tmp_path / "selected-run"
    result = run_robot(
        source,
        output_dir=output,
        output_root=tmp_path,
        task=" Single Invoice Smoke ",
        include_tags=("smoke", "critical", "smoke"),
        exclude_tags=("slow",),
    )

    assert result["ok"] is True
    assert result["selection"] == selection
    run_output = Path(result["output_dir"])
    events = [
        json.loads(line)
        for line in (run_output / "adh-rpa-events.jsonl").read_text(encoding="utf-8").splitlines()
    ]
    assert [
        event["payload"]["name"]
        for event in events
        if event["kind"] == "robot.task.start"
    ] == [
        "Single Invoice Smoke"
    ]
    summary = json.loads((run_output / "adh-rpa-run.json").read_text(encoding="utf-8"))
    assert summary["selection"] == selection


def test_tag_filters_can_select_a_debug_slice_without_a_task_name(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Tasks ***\n"
        "Tagged Smoke\n"
        "    [Tags]    smoke\n"
        "    Log    selected by tag\n\n"
        "Slow Failure\n"
        "    [Tags]    slow\n"
        "    Fail    excluded task ran\n",
        encoding="utf-8",
    )

    result = run_robot(
        source,
        output_dir=tmp_path / "tagged-run",
        output_root=tmp_path,
        include_tags=("smoke",),
        exclude_tags=("slow",),
    )

    assert result["ok"] is True
    assert result["selection"] == {
        "task": None,
        "include_tags": ["smoke"],
        "exclude_tags": ["slow"],
    }


def test_selection_validation_rejects_invalid_shape_and_unknown_task(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text("*** Tasks ***\nKnown\n    Log    known\n", encoding="utf-8")

    invalid = validate_robot(source, task=" ", include_tags="smoke")
    assert invalid["ok"] is False
    assert invalid["issues"] == ["invalid_task_selector", "invalid_include_tags"]

    unknown = validate_robot(source, task="Missing Task")
    assert unknown["ok"] is False
    assert unknown["issues"] == ["robot_dry_run_failed"]
    assert unknown["selection"] == {
        "task": "Missing Task",
        "include_tags": [],
        "exclude_tags": [],
    }


def test_failed_agent_keyword_emits_failure_evidence(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Tasks ***\nExpected Failure\n    Should Be Equal    left    right\n",
        encoding="utf-8",
    )

    result = run_robot(source, output_dir=tmp_path / "out", output_root=tmp_path)

    assert result["ok"] is False
    run_output = Path(result["output_dir"])
    events = (run_output / "adh-rpa-events.jsonl").read_text(encoding="utf-8")
    assert "robot.keyword.error" in events
    assert '"status": "FAIL"' in events
    assert not (run_output / "adh-rpa-evidence.json").exists()
    parsed = [json.loads(line) for line in events.splitlines()]
    summary = next(event for event in parsed if event["kind"] == "robot.run.summary")
    assert summary["payload"]["status"] == "failed"
    assert summary["payload"]["partial_effects"] is False
    assert result["diagnostics"]["failure_event_id"]
    run_summary = json.loads((run_output / "adh-rpa-run.json").read_text(encoding="utf-8"))
    assert run_summary["diagnostics"] == result["diagnostics"]


def test_variables_are_validated_against_workspace_schema(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text("*** Tasks ***\nValid\n    Log    hello\n", encoding="utf-8")
    (tmp_path / "variables.schema.json").write_text(
        json.dumps({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "properties": {"COUNT": {"type": "integer", "minimum": 1}},
            "required": ["COUNT"],
            "additionalProperties": False,
        }),
        encoding="utf-8",
    )
    variables = tmp_path / "variables.json"
    variables.write_text('{"COUNT": 0}', encoding="utf-8")

    result = validate_robot(source, variables=variables)

    assert result["ok"] is False
    assert result["issues"] == ["variables_schema_violation:COUNT:minimum"]


def test_validator_dry_run_rejects_unknown_keyword_signature(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Tasks ***\nInvalid\n    Keyword That Does Not Exist    value\n",
        encoding="utf-8",
    )

    result = validate_robot(source)

    assert result["ok"] is False
    assert result["issues"] == ["robot_dry_run_failed"]
    assert result["diagnostics"]["robot_dry_run_exit_code"] != 0


def test_run_rejects_output_outside_explicit_root(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text("*** Tasks ***\nValid\n    Log    hello\n", encoding="utf-8")

    result = run_robot(
        source,
        output_dir=tmp_path.parent / "outside",
        output_root=tmp_path,
    )

    assert result["ok"] is False
    assert result["error"] == "validation_failed"
    assert result["validation"]["issues"] == ["output_out_of_scope"]


def test_web_alpha_uses_minimal_baidu_smoke_and_defers_input_forms() -> None:
    authoring = (
        ROOT / "docs/design/agent-computer-use-rpa-authoring-design.md"
    ).read_text(encoding="utf-8")
    plan = (
        ROOT / "docs/design/agent-computer-use-windows-implementation-plan.md"
    ).read_text(encoding="utf-8")
    challenge = (
        ROOT / "docs/design/agent-computer-use-rpa-challenge-input-forms-design.md"
    ).read_text(encoding="utf-8")

    assert "RPA-WEB-SMOKE-01" in authoring
    assert "https://www.baidu.com/" in authoring
    assert "百度搜索 smoke 通过" in plan
    assert "RPA Challenge 10 轮 100%" not in plan
    assert "不阻塞 Stage 13" in challenge
    assert "https://www.rpachallenge.com/" in challenge
    assert "250–500 ms" in challenge


def test_baidu_web_smoke_is_agent_authored_and_uses_stable_selectors() -> None:
    workspace = ROOT / "tests/rpa/web/baidu_search"
    source = (workspace / "task.robot").read_text(encoding="utf-8")

    assert validate_robot(workspace)["ok"] is True
    assert "adh.robot.ADHLibrary" in source
    assert "https://www.baidu.com/" in source
    assert "List Apps" in source
    assert "List Windows" in source
    assert "Open App" in source
    assert "Focus Window" in source
    assert "Open Web Page" not in source
    assert "ancestor_role=document" in source
    assert "百度一下" in source
    assert "element_index" not in source
    assert "snapshot_id" not in source
    assert "Click Point" not in source
    assert "final-screenshot.png" in source
