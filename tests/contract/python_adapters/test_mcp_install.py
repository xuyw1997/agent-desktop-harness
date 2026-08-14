from __future__ import annotations

import tomllib
from pathlib import Path

from adh.mcp.install import install_mcp_config, mcp_status


def test_codex_install_is_idempotent_and_preserves_other_configuration(
    tmp_path: Path, monkeypatch
) -> None:
    executable = tmp_path / "adh.exe"
    executable.write_bytes(b"test")
    config = tmp_path / ".codex" / "config.toml"
    config.parent.mkdir(parents=True)
    config.write_text('[mcp_servers.other]\ncommand = "other"\n', encoding="utf-8")

    first = install_mcp_config(config, client="codex", executable=executable, probe=False)
    first_mtime = config.stat().st_mtime_ns

    def reject_rewrite(*_: object) -> None:
        raise AssertionError("unchanged Codex config was rewritten")

    monkeypatch.setattr("adh.mcp.install._atomic_write", reject_rewrite)
    second = install_mcp_config(config, client="codex", executable=executable, probe=False)

    assert first["ok"] is True
    assert first["updated"] is True
    assert first["restart_required"] is True
    assert second["updated"] is False
    assert second["restart_required"] is False
    assert config.stat().st_mtime_ns == first_mtime
    assert second["ok"] is True
    assert config.read_text(encoding="utf-8").count("[mcp_servers.adh]") == 1
    document = tomllib.loads(config.read_text(encoding="utf-8"))
    assert document["mcp_servers"]["other"]["command"] == "other"
    assert document["mcp_servers"]["adh"] == {
        "command": str(executable.resolve()),
        "args": ["mcp"],
        "enabled": True,
        "startup_timeout_sec": 20,
        "tool_timeout_sec": 300,
    }


def test_codex_status_rejects_a_stale_command(tmp_path: Path) -> None:
    executable = tmp_path / "adh.exe"
    executable.write_bytes(b"test")
    config = tmp_path / "config.toml"
    config.write_text('[mcp_servers.adh]\ncommand = "old.exe"\nargs = ["mcp"]\n', encoding="utf-8")

    result = mcp_status(config, client="codex", executable=executable, probe=False)

    assert result["ok"] is False
    assert result["configured"] is False
