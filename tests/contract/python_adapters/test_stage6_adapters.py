from __future__ import annotations

import base64
import io
import json
import struct
import sys
from argparse import Namespace
from pathlib import Path

from adh.cli import handle_execution
from adh.mcp.image_content import bmp_to_png
from adh.mcp.server import MCPExecutionServer, TOOL_NAMES, serve_stdio
from adh.python_runtime.execution_service import PythonExecutionService

from tests.contract.windows_protocol.test_stage6_execution import service


def _json_content(call: dict[str, object]) -> dict[str, object]:
    assert "structuredContent" not in call
    content = call["content"]
    assert isinstance(content, list)
    text = next(item for item in content if isinstance(item, dict) and item.get("type") == "text")
    return json.loads(str(text["text"]))


def test_cli_run_python_adds_the_same_failure_diagnostics_as_mcp(monkeypatch) -> None:
    result = {
        "status": "error",
        "session_id": "session-1",
        "cell_id": "cell-1",
        "partial_effects": True,
    }
    emitted: list[dict[str, object]] = []

    class FakeService:
        def current_session(self) -> dict[str, str]:
            return {"session_id": "session-1"}

        def run_python(self, **_: object) -> dict[str, object]:
            return result

    diagnostics = {
        "execution_id": "cell-1",
        "failure_event_id": "event-1",
        "event_excerpt": [{"event_id": "event-1", "kind": "python.cell.error"}],
        "log_ref": {"kind": "jsonl", "path": "events.jsonl"},
    }
    monkeypatch.setattr("adh.python_runtime.PythonExecutionService", FakeService)
    monkeypatch.setattr("adh.execution_diagnostics.diagnostics_for_cell", lambda _: diagnostics)
    monkeypatch.setattr("adh.cli.emit", lambda value, **_: emitted.append(value))

    exit_code = handle_execution(Namespace(
        command="run_python",
        code="raise RuntimeError()",
        file=None,
        session_id=None,
        timeout_ms=30_000,
    ))

    assert exit_code == 1
    assert emitted == [{**result, "diagnostics": diagnostics}]


def test_mcp_inventory_includes_python_session_and_rpa_tools() -> None:
    server = MCPExecutionServer(service())
    response = server.handle({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}})
    assert response is not None
    assert tuple(tool["name"] for tool in response["result"]["tools"]) == TOOL_NAMES
    assert TOOL_NAMES == (
        "start_session",
        "run_python",
        "reset_python",
        "close_session",
        "init_rpa",
        "validate_rpa",
        "run_rpa",
        "read_log_events",
    )
    tools_by_name = {tool["name"]: tool for tool in response["result"]["tools"]}
    for name in ("validate_rpa", "run_rpa"):
        properties = tools_by_name[name]["inputSchema"]["properties"]
        assert properties["task"]["type"] == ["string", "null"]
        assert properties["include_tags"]["type"] == ["array", "null"]
        assert properties["exclude_tags"]["type"] == ["array", "null"]


class _ReconfigurableStringIO(io.StringIO):
    def __init__(self, value: str = ""):
        super().__init__(value)
        self.configured_encoding: str | None = None

    def reconfigure(self, *, encoding: str) -> None:
        self.configured_encoding = encoding


def test_mcp_stdio_is_forced_to_utf8(monkeypatch) -> None:
    reader = _ReconfigurableStringIO("")
    writer = _ReconfigurableStringIO()
    monkeypatch.setattr(sys, "stdin", reader)
    monkeypatch.setattr(sys, "stdout", writer)

    assert serve_stdio() == 0
    assert reader.configured_encoding == "utf-8"
    assert writer.configured_encoding == "utf-8"


def test_cli_and_mcp_service_paths_have_canonical_parity() -> None:
    current: PythonExecutionService = service()
    cli_session = current.start_session(entry_adapter="cli")
    cli = current.run_python(code="emit({'value': 42})\n6 * 7", session_id=cli_session["session_id"], entry_adapter="cli")
    mcp_server = MCPExecutionServer(current)
    call = mcp_server.call_tool("run_python", {"code": "emit({'value': 42})\n6 * 7"})
    mcp = _json_content(call)
    assert mcp == {
        "status": "ok",
        "emitted": [{"type": "json", "value": {"value": 42}}],
    }
    assert cli["status"] == mcp["status"]
    assert cli["emitted"] == mcp["emitted"]
    assert cli["entry_adapter"] == "cli"


def test_mcp_lifecycle_results_are_compact_json_content() -> None:
    current = service()
    server = MCPExecutionServer(current)
    started = _json_content(server.call_tool("start_session", {}))
    assert started["status"] == "ready"
    assert isinstance(started["session_id"], str)
    assert isinstance(started["worker_generation"], int)
    assert "worker_pid" not in started
    assert "started_at" not in started

    reset = _json_content(server.call_tool("reset_python", {}))
    assert reset == {
        "status": "reset",
        "session_id": started["session_id"],
        "worker_generation": started["worker_generation"] + 1,
    }
    closed = _json_content(server.call_tool("close_session", {}))
    assert closed == {"status": "closed", "session_id": started["session_id"]}


def test_mcp_validate_rpa_returns_structured_validation(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Tasks ***\nAgent Authored\n    Log    validated through MCP\n",
        encoding="utf-8",
    )

    call = MCPExecutionServer(service()).call_tool(
        "validate_rpa", {"path": str(source), "task": "Agent Authored"}
    )

    assert call["isError"] is False
    payload = _json_content(call)
    assert payload["ok"] is True
    assert payload["source_author"] == "agent"
    assert payload["robot_files"] == [str(source.resolve())]
    assert payload["selection"] == {
        "task": "Agent Authored",
        "include_tags": [],
        "exclude_tags": [],
    }


def test_mcp_reads_bounded_raw_log_pages(tmp_path: Path) -> None:
    log = tmp_path / "adh-rpa-events.jsonl"
    log.write_text(
        "".join(
            json.dumps({
                "event_id": f"event-{index}",
                "execution_id": "run-1" if index < 5 else "run-2",
                "parent_event_id": "parent-1" if index in {2, 3} else None,
                "kind": "robot.keyword.end",
                "payload": {"index": index},
            }) + "\n"
            for index in range(7)
        ),
        encoding="utf-8",
    )
    server = MCPExecutionServer(service())

    newest = _json_content(server.call_tool(
        "read_log_events",
        {"path": str(log), "execution_id": "run-1", "limit": 2},
    ))
    older = _json_content(server.call_tool(
        "read_log_events",
        {
            "path": str(log),
            "execution_id": "run-1",
            "cursor": newest["page"]["previous_cursor"],
            "limit": 2,
        },
    ))

    assert [item["event_id"] for item in newest["events"]] == ["event-3", "event-4"]
    assert [item["event_id"] for item in older["events"]] == ["event-1", "event-2"]
    assert newest["events"][0]["payload"] == {"index": 3}
    assert newest["source_truncated"] is False


def test_mcp_validate_rpa_preserves_nonblocking_source_health_warnings(
    tmp_path: Path,
) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Settings ***\n"
        "Library    adh.robot.ADHLibrary\n\n"
        "*** Tasks ***\n"
        "Agent Warning\n"
        "    ${window}=    Evaluate    None\n"
        "    ${observation}=    Observe Window    ${window}\n"
        "    ${unused}=    Find Element    ${observation}    role=button\n"
        "    Log    done\n",
        encoding="utf-8",
    )

    call = MCPExecutionServer(service()).call_tool("validate_rpa", {"path": str(source)})

    assert call["isError"] is False
    payload = _json_content(call)
    assert payload["ok"] is True
    assert payload["issues"] == []
    assert payload["warnings"] == ["unused_ui_selector:task.robot:8"]


def test_mcp_init_rpa_matches_cli_scaffold_and_refuses_overwrite(tmp_path: Path) -> None:
    workspace = tmp_path / "invoice"
    server = MCPExecutionServer(service())

    created = server.call_tool(
        "init_rpa",
        {"out": str(workspace), "name": "invoice"},
    )

    assert created["isError"] is False
    payload = _json_content(created)
    assert payload["ok"] is True
    assert payload["out"] == str(workspace.resolve())
    assert payload["name"] == "invoice"
    assert payload["business_steps_generated"] is False
    assert {Path(path).name for path in payload["created"]} == {
        "README.md",
        "defaults.yaml",
        "task.robot",
        "variables.schema.json",
        "sample-input.json",
    }

    refused = server.call_tool(
        "init_rpa",
        {"out": str(workspace), "name": "invoice"},
    )

    assert refused["isError"] is True
    assert _json_content(refused) == {
        "ok": False,
        "error": "workspace_not_empty",
        "out": str(workspace.resolve()),
    }


def test_mcp_run_rpa_executes_robot_and_returns_reports(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Tasks ***\n"
        "Agent Smoke\n"
        "    [Tags]    smoke\n"
        "    Log    executed through MCP\n\n"
        "Full Failure\n"
        "    [Tags]    slow\n"
        "    Fail    must be filtered\n",
        encoding="utf-8",
    )
    output = tmp_path / "run"

    call = MCPExecutionServer(service()).call_tool(
        "run_rpa",
        {
            "path": str(source),
            "output_dir": str(output),
            "output_root": str(tmp_path),
            "task": "Agent Smoke",
            "include_tags": ["smoke"],
            "exclude_tags": ["slow"],
        },
    )

    assert call["isError"] is False
    payload = _json_content(call)
    assert payload["ok"] is True
    assert payload["status"] == "passed"
    assert payload["selection"] == {
        "task": "Agent Smoke",
        "include_tags": ["smoke"],
        "exclude_tags": ["slow"],
    }
    assert set(payload["artifacts"]) == {
        "output.xml",
        "log.html",
        "report.html",
        "adh-rpa-events.jsonl",
        "adh-rpa-run.json",
    }


def test_mcp_rpa_validation_failure_is_a_tool_error(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Tasks ***\nUnsafe\n    Log    snapshot_id=snap_1\n",
        encoding="utf-8",
    )

    call = MCPExecutionServer(service()).call_tool("run_rpa", {"path": str(source)})

    assert call["isError"] is True
    payload = _json_content(call)
    assert payload["ok"] is False
    assert payload["error"] == "validation_failed"


class _ImageService:
    def __init__(self, result: dict[str, object]):
        self.result = result

    def start_session(self, **_: object) -> dict[str, object]:
        return {"session_id": "session-image"}

    def run_python(self, **_: object) -> dict[str, object]:
        return self.result

    def close_session(self, _: str) -> dict[str, object]:
        return {"status": "closed"}


def _bmp(path: Path) -> None:
    pixels = bytes((10, 20, 30, 255, 40, 50, 60, 255))
    header = (
        b"BM"
        + struct.pack("<I", 54 + len(pixels))
        + b"\0\0\0\0"
        + struct.pack("<I", 54)
        + struct.pack("<IiiHHIIiiII", 40, 2, -1, 1, 32, 0, len(pixels), 0, 0, 0, 0)
    )
    path.write_bytes(header + pixels)


def _png(path: Path) -> None:
    source = path.with_suffix(".source.bmp")
    _bmp(source)
    path.write_bytes(bmp_to_png(source.read_bytes()))
    source.unlink()


def test_mcp_run_python_returns_one_png_image_for_the_latest_screenshot(tmp_path: Path) -> None:
    first = tmp_path / "first.png"
    latest = tmp_path / "latest.png"
    _png(first)
    _png(latest)
    artifacts = [
        {"id": "image-first", "kind": "image", "media_type": "image/png", "path": str(first)},
        {"id": "image-latest", "kind": "image", "media_type": "image/png", "path": str(latest)},
    ]
    structured = {
        "status": "ok",
        "completed_action_count": 0,
        "artifacts": artifacts,
        "emitted": [{"type": "json", "value": {"snapshot_id": "snapshot-latest", "artifacts": [artifacts[-1]]}}],
    }
    call = MCPExecutionServer(_ImageService(structured)).call_tool("run_python", {"code": "emit(state)"})
    payload = _json_content(call)
    images = [item for item in call["content"] if item["type"] == "image"]
    assert len(images) == 1
    assert images[0]["mimeType"] == "image/png"
    assert base64.b64decode(images[0]["data"]) == latest.read_bytes()
    assert images[0]["_meta"] == {
        "adh/artifactId": "image-latest",
        "adh/snapshotId": "snapshot-latest",
    }
    assert "data" not in json.dumps(payload)
    assert payload["emitted"] == structured["emitted"]
    assert payload["artifacts"] == [artifacts[0]]


def test_mcp_run_rpa_inlines_the_final_screenshot(tmp_path: Path, monkeypatch) -> None:
    screenshot = tmp_path / "final-screenshot.png"
    _png(screenshot)

    def fake_run_robot(*_: object, **__: object) -> dict[str, object]:
        return {
            "ok": True,
            "status": "passed",
            "exit_code": 0,
            "run_id": "rpa-test",
            "path": str(tmp_path / "task.robot"),
            "output_dir": str(tmp_path),
            "artifacts": {"final-screenshot.png": str(screenshot)},
            "stdout": "",
            "stderr": "",
        }

    monkeypatch.setattr("adh.mcp.server.run_robot", fake_run_robot)
    call = MCPExecutionServer(service()).call_tool(
        "run_rpa", {"path": str(tmp_path / "task.robot")}
    )

    images = [item for item in call["content"] if item["type"] == "image"]
    assert call["isError"] is False
    assert len(images) == 1
    assert images[0]["mimeType"] == "image/png"
    assert base64.b64decode(images[0]["data"]) == screenshot.read_bytes()
    assert images[0]["_meta"] == {"adh/artifactId": "rpa-test:final-screenshot"}


def test_mcp_still_converts_legacy_bmp_artifacts(tmp_path: Path) -> None:
    screenshot = tmp_path / "legacy.bmp"
    _bmp(screenshot)
    structured = {
        "status": "ok",
        "completed_action_count": 0,
        "artifacts": [
            {"id": "legacy", "kind": "image", "media_type": "image/bmp", "path": str(screenshot)}
        ],
        "emitted": [],
    }

    call = MCPExecutionServer(_ImageService(structured)).call_tool("run_python", {"code": "pass"})

    image = next(item for item in call["content"] if item["type"] == "image")
    assert image["mimeType"] == "image/png"
    assert base64.b64decode(image["data"]).startswith(b"\x89PNG\r\n\x1a\n")


def test_mcp_image_failure_keeps_json_result_and_returns_tree_fallback(tmp_path: Path) -> None:
    missing = tmp_path / "missing.bmp"
    structured = {
        "status": "ok",
        "completed_action_count": 0,
        "artifacts": [{"id": "missing", "kind": "image", "media_type": "image/bmp", "path": str(missing)}],
        "emitted": [],
    }
    call = MCPExecutionServer(_ImageService(structured)).call_tool("run_python", {"code": "emit(state)"})
    payload = _json_content(call)
    assert call["isError"] is False
    assert not any(item["type"] == "image" for item in call["content"])
    assert "textual tree fallback" in call["content"][-1]["text"]
    assert payload["artifacts"] == structured["artifacts"]


def test_mcp_run_python_only_returns_non_default_execution_metadata() -> None:
    structured = {
        "status": "error",
        "completed_action_count": 2,
        "has_side_effects": True,
        "partial_effects": True,
        "emitted": [],
        "emitted_truncated": True,
        "emitted_original_bytes": 70000,
        "emitted_limit_bytes": 32768,
        "emitted_preview": "[{\"type\":\"json\"",
        "emitted_overflow_artifact_id": "artifact-emitted",
        "emitted_dropped_count": 3,
        "emitted_duplicate_count": 1,
        "stdout": "",
        "stderr": "trace",
        "stdout_truncated": False,
        "stderr_truncated": True,
        "artifacts": [{
            "id": "artifact-emitted",
            "kind": "file",
            "media_type": "application/json",
            "path": r"C:\ADH\artifacts\artifact-emitted.json",
        }],
        "error": {"code": "worker_crashed", "message": "failed"},
        "adh_version": "0.1.10",
        "runtime_id": "runtime-test",
        "session_id": "session-test",
        "cell_id": "cell-test",
        "duration_ms": 10,
    }
    call = MCPExecutionServer(_ImageService(structured)).call_tool("run_python", {"code": "raise Exception()"})
    assert call["isError"] is True
    payload = _json_content(call)
    diagnostics = payload.pop("diagnostics")
    assert diagnostics["execution_id"] == "cell-test"
    assert diagnostics["cell_id"] == "cell-test"
    assert diagnostics["session_id"] == "session-test"
    assert payload == {
        "status": "error",
        "emitted": [],
        "completed_action_count": 2,
        "partial_effects": True,
        "stderr": "trace",
        "error": {"code": "worker_crashed", "message": "failed"},
        "artifacts": [{
            "id": "artifact-emitted",
            "kind": "file",
            "media_type": "application/json",
            "path": r"C:\ADH\artifacts\artifact-emitted.json",
        }],
        "truncation": {
            "emitted_dropped_count": 3,
            "emitted_original_bytes": 70000,
            "emitted_limit_bytes": 32768,
            "emitted_preview": "[{\"type\":\"json\"",
            "complete_output_artifact_id": "artifact-emitted",
            "emitted_duplicate_count": 1,
            "stderr": True,
        },
    }
