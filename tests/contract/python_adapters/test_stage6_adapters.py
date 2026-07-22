from __future__ import annotations

import base64
import io
import struct
import sys
from pathlib import Path

from adh.mcp.server import MCPExecutionServer, TOOL_NAMES, serve_stdio
from adh.python_runtime.execution_service import PythonExecutionService

from tests.contract.windows_protocol.test_stage6_execution import service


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
    mcp = call["structuredContent"]
    for field in ("adh_version", "runtime_id", "status", "emitted", "stdout", "stderr", "error"):
        assert cli[field] == mcp[field]
    assert cli["entry_adapter"] == "cli"
    assert mcp["entry_adapter"] == "mcp"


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
    images = [item for item in call["content"] if item["type"] == "image"]
    assert len(images) == 1
    assert images[0]["mimeType"] == "image/png"
    assert base64.b64decode(images[0]["data"]).startswith(b"\x89PNG\r\n\x1a\n")
    assert images[0]["_meta"] == {
        "adh/artifactId": "image-latest",
        "adh/snapshotId": "snapshot-latest",
    }
    assert "data" not in call["structuredContent"]


def test_mcp_image_failure_keeps_structured_result_and_returns_tree_fallback(tmp_path: Path) -> None:
    missing = tmp_path / "missing.bmp"
    structured = {
        "status": "ok",
        "completed_action_count": 0,
        "artifacts": [{"id": "missing", "kind": "image", "media_type": "image/bmp", "path": str(missing)}],
        "emitted": [],
    }
    call = MCPExecutionServer(_ImageService(structured)).call_tool("run_python", {"code": "emit(state)"})
    assert call["isError"] is False
    assert call["structuredContent"] is structured
    assert not any(item["type"] == "image" for item in call["content"])
    assert "textual tree fallback" in call["content"][-1]["text"]
