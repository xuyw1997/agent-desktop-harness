from __future__ import annotations

import base64
import io
import json
import struct
import sys
from pathlib import Path

from adh.mcp.server import MCPExecutionServer, TOOL_NAMES, serve_stdio
from adh.python_runtime.execution_service import PythonExecutionService

from tests.contract.windows_protocol.test_stage6_execution import service


def _json_content(call: dict[str, object]) -> dict[str, object]:
    assert "structuredContent" not in call
    content = call["content"]
    assert isinstance(content, list)
    text = next(item for item in content if isinstance(item, dict) and item.get("type") == "text")
    return json.loads(str(text["text"]))


def test_mcp_inventory_is_exactly_four_tools() -> None:
    server = MCPExecutionServer(service())
    response = server.handle({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}})
    assert response is not None
    assert tuple(tool["name"] for tool in response["result"]["tools"]) == TOOL_NAMES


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


def test_mcp_run_python_returns_one_png_image_for_the_latest_screenshot(tmp_path: Path) -> None:
    first = tmp_path / "first.bmp"
    latest = tmp_path / "latest.bmp"
    _bmp(first)
    _bmp(latest)
    artifacts = [
        {"id": "image-first", "kind": "image", "media_type": "image/bmp", "path": str(first)},
        {"id": "image-latest", "kind": "image", "media_type": "image/bmp", "path": str(latest)},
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
    assert base64.b64decode(images[0]["data"]).startswith(b"\x89PNG\r\n\x1a\n")
    assert images[0]["_meta"] == {
        "adh/artifactId": "image-latest",
        "adh/snapshotId": "snapshot-latest",
    }
    assert "data" not in json.dumps(payload)
    assert payload["emitted"] == structured["emitted"]
    assert payload["artifacts"] == [artifacts[0]]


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
        "emitted_dropped_count": 3,
        "emitted_duplicate_count": 1,
        "stdout": "",
        "stderr": "trace",
        "stdout_truncated": False,
        "stderr_truncated": True,
        "artifacts": [],
        "error": {"code": "worker_crashed", "message": "failed"},
        "adh_version": "0.1.0",
        "runtime_id": "runtime-test",
        "session_id": "session-test",
        "cell_id": "cell-test",
        "duration_ms": 10,
    }
    call = MCPExecutionServer(_ImageService(structured)).call_tool("run_python", {"code": "raise Exception()"})
    assert call["isError"] is True
    assert _json_content(call) == {
        "status": "error",
        "emitted": [],
        "completed_action_count": 2,
        "partial_effects": True,
        "stderr": "trace",
        "error": {"code": "worker_crashed", "message": "failed"},
        "truncation": {
            "emitted_dropped_count": 3,
            "emitted_duplicate_count": 1,
            "stderr": True,
        },
    }
