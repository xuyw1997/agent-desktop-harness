from __future__ import annotations

import base64
import json
import os
import subprocess
from pathlib import Path

import pytest


pytestmark = pytest.mark.skipif(
    os.name != "nt" or os.environ.get("ADH_RUN_MCP_IMAGE_INTEGRATION") != "1",
    reason="requires the installed Windows ADH payload and an interactive desktop",
)


def test_installed_mcp_returns_png_and_cli_exports_the_same_artifact(tmp_path: Path) -> None:
    executable = Path(os.environ.get("LOCALAPPDATA", "")) / "Programs" / "ADH" / "payload" / "adh.exe"
    assert executable.is_file()
    code = (
        "windows = computer.list_windows(app='notepad.exe')\n"
        "window = windows[0] if windows else computer.launch_app("
        "app=r'C:\\Windows\\System32\\notepad.exe').windows[0]\n"
        "state = computer.observe(window, include_screenshot=True, include_tree=True)\n"
        "emit(state)"
    )
    requests = [
        {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "adh-integration", "version": "0.1.10"},
            },
        },
        {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "start_session", "arguments": {}}},
        {
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {"name": "run_python", "arguments": {"code": code, "timeout_ms": 30_000}},
        },
        {"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "close_session", "arguments": {}}},
    ]
    payload = "".join(json.dumps(request, separators=(",", ":")) + "\n" for request in requests)
    completed = subprocess.run(
        [str(executable), "mcp"],
        input=payload,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        timeout=60,
        check=False,
        creationflags=subprocess.CREATE_NO_WINDOW,
    )
    assert completed.returncode == 0, completed.stderr
    responses = {item["id"]: item for item in map(json.loads, completed.stdout.splitlines())}
    result = responses[3]["result"]
    assert result["isError"] is False, json.dumps(result, ensure_ascii=False, indent=2)
    assert "structuredContent" not in result
    text = next(item for item in result["content"] if item["type"] == "text")
    payload = json.loads(text["text"])
    assert payload["status"] == "ok"
    images = [item for item in result["content"] if item["type"] == "image"]
    assert len(images) == 1
    image = images[0]
    assert image["mimeType"] == "image/png"
    assert base64.b64decode(image["data"]).startswith(b"\x89PNG\r\n\x1a\n")
    artifact_id = image["_meta"]["adh/artifactId"]
    emitted = payload["emitted"][-1]["value"]
    assert emitted["snapshot_id"] == image["_meta"]["adh/snapshotId"]
    assert any(item["id"] == artifact_id for item in emitted["artifacts"])

    exported = tmp_path / "mcp-screenshot.png"
    export = subprocess.run(
        [str(executable), "artifact", "export", artifact_id, "--output", str(exported)],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        timeout=30,
        check=False,
        creationflags=subprocess.CREATE_NO_WINDOW,
    )
    assert export.returncode == 0, export.stderr
    export_result = json.loads(export.stdout)
    assert export_result["ok"] is True
    assert export_result["artifact"]["id"] == artifact_id
    assert export_result["size_bytes"] == exported.stat().st_size
    assert len(export_result["sha256"]) == 64
    assert exported.read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
