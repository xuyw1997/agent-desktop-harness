from __future__ import annotations

from pathlib import Path

from adh.cli import build_parser
from adh.mcp.server import TOOL_NAMES
from adh.rpa import init_rpa_workspace, package_rpa, run_robot, validate_robot


def test_rpa_cli_exposes_agent_authoring_init_not_session_draft() -> None:
    parser = build_parser()
    args = parser.parse_args(
        ["rpa", "init", "--out", "tasks/example", "--name", "example"]
    )

    assert args.rpa_command == "init"
    assert args.name == "example"


def test_cli_execution_commands_exactly_match_mcp_tool_names() -> None:
    parser = build_parser()
    execution_commands = {
        "start_session",
        "run_python",
        "reset_python",
        "close_session",
    }

    assert execution_commands == set(TOOL_NAMES)
    for command in execution_commands:
        argv = [command]
        if command == "run_python":
            argv += ["--code", "6 * 7"]
        assert parser.parse_args(argv).command == command
    choices = parser._subparsers._group_actions[0].choices
    assert "dev" not in choices
    assert "python" not in choices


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

    result = run_robot(source, output_dir=tmp_path / "out")

    assert result["ok"] is True
    assert result["source_author"] == "agent"
    assert set(result["artifacts"]) == {"output.xml", "log.html", "report.html"}


def test_agent_authored_rpa_package_is_deterministic(tmp_path: Path) -> None:
    workspace = tmp_path / "workspace"
    assert init_rpa_workspace(workspace, "invoice")["ok"] is True
    first = tmp_path / "first.zip"
    second = tmp_path / "second.zip"

    assert package_rpa(workspace, first)["ok"] is True
    assert package_rpa(workspace, second)["ok"] is True

    assert first.read_bytes() == second.read_bytes()
