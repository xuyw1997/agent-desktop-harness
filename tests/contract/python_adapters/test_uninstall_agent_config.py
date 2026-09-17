from __future__ import annotations

import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tomllib

import pytest


HELPER = Path(__file__).resolve().parents[3] / "scripts/windows/uninstall-agent-config.py"
SPEC = importlib.util.spec_from_file_location("uninstall_agent_config", HELPER)
assert SPEC and SPEC.loader
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


def test_codex_preserves_other_servers_and_settings(tmp_path):
    path = tmp_path / "config.toml"
    path.write_text(
        'model = "keep-me"\n'
        '# BEGIN ADH MCP (managed by `adh install mcp`)\n'
        '[mcp_servers.adh]\ncommand = "old-adh"\n'
        '[mcp_servers.adh.env]\nVALUE = "old"\n'
        '# END ADH MCP\n'
        '[mcp_servers.other]\ncommand = "keep-this"\n'
        '[[items]]\nname = "keep-array"\n', encoding="utf-8",
    )
    result = MODULE.clean_config(path)
    parsed = tomllib.loads(result)
    assert parsed == {
        "model": "keep-me",
        "mcp_servers": {"other": {"command": "keep-this"}},
        "items": [{"name": "keep-array"}],
    }


def test_claude_preserves_other_configuration(tmp_path):
    path = tmp_path / "claude.json"
    path.write_text(json.dumps({
        "theme": "dark", "mcpServers": {"adh": {"command": "old"}, "other": {"args": ["a"]}},
    }), encoding="utf-8")
    assert json.loads(MODULE.clean_config(path)) == {
        "theme": "dark", "mcpServers": {"other": {"args": ["a"]}},
    }


def test_unsupported_inline_toml_fails_without_modification(tmp_path):
    path = tmp_path / "config.toml"
    source = 'mcp_servers = { adh = { command = "old" }, other = { command = "keep" } }\n'
    path.write_text(source, encoding="utf-8")
    with pytest.raises(ValueError, match="Cannot safely remove"):
        MODULE.clean_config(path)
    assert path.read_text(encoding="utf-8") == source


def test_backup_and_idempotent_second_run(tmp_path):
    path = tmp_path / "config.toml"
    source = b'model = "keep"\r\n[mcp_servers.adh]\r\ncommand = "old"\r\n'
    path.write_bytes(source)
    backups = tmp_path / "backups"
    command = [sys.executable, str(HELPER), "--backup", str(backups), str(path)]
    subprocess.run(command[:2] + ["--check"] + command[2:], check=True)
    assert path.read_bytes() == source
    assert not backups.exists()
    subprocess.run(command, check=True)
    assert (backups / "0-config.toml.bak").read_bytes() == source
    assert tomllib.loads(path.read_text()) == {"model": "keep"}
    subprocess.run(command, check=True)
    assert (backups / "0-config.toml.bak").read_bytes() == source
