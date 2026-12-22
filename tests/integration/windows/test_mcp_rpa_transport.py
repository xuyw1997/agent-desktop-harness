from __future__ import annotations

import base64
import json
import os
import subprocess
from pathlib import Path

import pytest


pytestmark = pytest.mark.skipif(
    os.name != "nt" or os.environ.get("ADH_RUN_MCP_RPA_INTEGRATION") != "1",
    reason="requires the installed Windows ADH payload and an interactive desktop",
)

ROOT = Path(__file__).resolve().parents[3]


def test_installed_mcp_validates_and_runs_agent_authored_rpa(tmp_path: Path) -> None:
    executable = (
        Path(os.environ.get("LOCALAPPDATA", ""))
        / "Programs"
        / "ADH"
        / "payload"
        / "adh.exe"
    )
    workspace = ROOT / "tests" / "rpa" / "web" / "baidu_search"
    source = workspace / "task.robot"
    variables = workspace / "testdata" / "smoke.json"
    output = tmp_path / "run"
    initialized_workspace = tmp_path / "initialized"
    requests = [
        {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "adh-rpa-integration", "version": "0.1.10"},
            },
        },
        {"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}},
        {
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "init_rpa",
                "arguments": {"out": str(initialized_workspace), "name": "initialized"},
            },
        },
        {
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "validate_rpa",
                "arguments": {
                    "path": str(workspace),
                    "task": "Search Baidu With A Parameterized Query",
                },
            },
        },
        {
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "run_rpa",
                "arguments": {
                    "path": str(source),
                    "variables": str(variables),
                    "output_dir": str(output),
                    "output_root": str(tmp_path),
                    "task": "Search Baidu With A Parameterized Query",
                },
            },
        },
    ]
    wire = "".join(json.dumps(request, separators=(",", ":")) + "\n" for request in requests)

    completed = subprocess.run(
        [str(executable), "mcp"],
        input=wire,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        timeout=120,
        check=False,
        creationflags=subprocess.CREATE_NO_WINDOW,
    )

    assert completed.returncode == 0, completed.stderr
    responses = {item["id"]: item for item in map(json.loads, completed.stdout.splitlines())}
    inventory = tuple(tool["name"] for tool in responses[2]["result"]["tools"])
    assert inventory == (
        "start_session",
        "run_python",
        "reset_python",
        "close_session",
        "init_rpa",
        "validate_rpa",
        "run_rpa",
    )
    initialized = responses[3]["result"]
    assert initialized["isError"] is False
    initialized_text = next(item for item in initialized["content"] if item["type"] == "text")
    initialized_payload = json.loads(initialized_text["text"])
    assert initialized_payload["ok"] is True
    assert initialized_payload["business_steps_generated"] is False
    assert (initialized_workspace / "task.robot").is_file()

    validated = responses[4]["result"]
    assert validated["isError"] is False
    validated_text = next(item for item in validated["content"] if item["type"] == "text")
    validated_payload = json.loads(validated_text["text"])
    assert validated_payload["ok"] is True
    assert validated_payload["selection"] == {
        "task": "Search Baidu With A Parameterized Query",
        "include_tags": [],
        "exclude_tags": [],
    }

    executed = responses[5]["result"]
    assert executed["isError"] is False
    executed_text = next(item for item in executed["content"] if item["type"] == "text")
    executed_payload = json.loads(executed_text["text"])
    assert executed_payload["status"] == "passed"
    assert executed_payload["selection"] == validated_payload["selection"]
    assert set(executed_payload["artifacts"]) == {
        "output.xml",
        "log.html",
        "report.html",
        "adh-rpa-events.jsonl",
        "adh-rpa-run.json",
        "final-screenshot.png",
    }
    images = [item for item in executed["content"] if item["type"] == "image"]
    assert len(images) == 1
    assert images[0]["mimeType"] == "image/png"
    assert base64.b64decode(images[0]["data"]).startswith(b"\x89PNG\r\n\x1a\n")
