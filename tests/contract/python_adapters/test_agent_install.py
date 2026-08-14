from __future__ import annotations

import tomllib
from pathlib import Path

from adh import agent_install
from adh.agent_install import (
    agent_skill_destination,
    install_agent_integration,
    resolve_agent_skill_source,
    validate_agent_skill,
)
from adh.cli import build_parser


def _skill(root: Path, *, complete: bool = True) -> Path:
    source = root / "packaged" / "skills" / "adh"
    references = source / "references"
    references.mkdir(parents=True)
    (source / "SKILL.md").write_text(
        "---\nname: adh\ndescription: test\n---\nRead `references/api.md`.\n",
        encoding="utf-8",
    )
    if complete:
        (references / "api.md").write_text("# API\n", encoding="utf-8")
    return source


def test_agent_install_replaces_only_adh_skill_and_configures_mcp(tmp_path: Path) -> None:
    source = _skill(tmp_path)
    skills = tmp_path / ".agents" / "skills"
    destination = skills / "adh"
    destination.mkdir(parents=True)
    (destination / "stale.md").write_text("stale", encoding="utf-8")
    other = skills / "other" / "SKILL.md"
    other.parent.mkdir()
    other.write_text("other", encoding="utf-8")
    executable = tmp_path / "adh.exe"
    executable.write_bytes(b"test")
    config = tmp_path / ".codex" / "config.toml"
    config.parent.mkdir()
    config.write_text('[mcp_servers.other]\ncommand = "other"\n', encoding="utf-8")

    first = install_agent_integration(
        config,
        client="codex",
        executable=executable,
        probe=False,
        skill_source=source,
        skill_destination=destination,
    )
    second = install_agent_integration(
        config,
        client="codex",
        executable=executable,
        probe=False,
        skill_source=source,
        skill_destination=destination,
    )

    assert first["ok"] is True
    assert first["skill"]["replaced"] is True
    assert first["skill"]["updated"] is True
    assert second["ok"] is True
    assert second["skill"]["replaced"] is False
    assert second["skill"]["updated"] is False
    assert second["mcp"]["updated"] is False
    assert second["restart_required"] is False
    assert (destination / "SKILL.md").is_file()
    assert (destination / "references" / "api.md").is_file()
    assert not (destination / "stale.md").exists()
    assert other.read_text(encoding="utf-8") == "other"
    document = tomllib.loads(config.read_text(encoding="utf-8"))
    assert document["mcp_servers"]["other"]["command"] == "other"
    assert document["mcp_servers"]["adh"]["command"] == str(executable.resolve())
    assert config.read_text(encoding="utf-8").count("[mcp_servers.adh]") == 1


def test_agent_install_rejects_incomplete_packaged_skill_before_writing_config(tmp_path: Path) -> None:
    source = _skill(tmp_path, complete=False)
    executable = tmp_path / "adh.exe"
    executable.write_bytes(b"test")
    config = tmp_path / "config.toml"
    destination = tmp_path / ".agents" / "skills" / "adh"

    result = install_agent_integration(
        config,
        executable=executable,
        probe=False,
        skill_source=source,
        skill_destination=destination,
    )

    assert result["ok"] is False
    assert result["error"] == "agent_install_preparation_failed"
    assert not config.exists()
    assert not destination.exists()


def test_validate_agent_skill_uses_entry_references_as_the_contract(tmp_path: Path) -> None:
    source = _skill(tmp_path)

    assert validate_agent_skill(source) == ["SKILL.md", "references/api.md"]


def test_validate_agent_skill_routes_nested_subskill(tmp_path: Path) -> None:
    source = _skill(tmp_path)
    subskill = source / "subskills" / "screenshot-text-extraction" / "SKILL.md"
    subskill.parent.mkdir(parents=True)
    subskill.write_text(
        "---\nname: screenshot-text-extraction\ndescription: test\n---\n",
        encoding="utf-8",
    )
    with (source / "SKILL.md").open("a", encoding="utf-8") as handle:
        handle.write("Read `subskills/screenshot-text-extraction/SKILL.md`.\n")

    assert validate_agent_skill(source) == [
        "SKILL.md",
        "references/api.md",
        "subskills/screenshot-text-extraction/SKILL.md",
    ]


def test_validate_agent_skill_rejects_parent_reference(tmp_path: Path) -> None:
    source = _skill(tmp_path)
    (source / "SKILL.md").write_text(
        "---\nname: adh\ndescription: test\n---\nRead `references/../SKILL.md`.\n",
        encoding="utf-8",
    )

    try:
        validate_agent_skill(source)
    except OSError as exc:
        assert "references/../SKILL.md" in str(exc)
    else:
        raise AssertionError("parent reference unexpectedly passed validation")


def test_installed_command_resolves_packaged_source_and_shared_destination(
    tmp_path: Path, monkeypatch
) -> None:
    install_root = tmp_path / "install"
    source = _skill(install_root)
    packaged = install_root / "skills" / "adh"
    packaged.parent.mkdir(parents=True)
    source.replace(packaged)
    profile = tmp_path / "profile"
    monkeypatch.setenv("ADH_INSTALL_ROOT", str(install_root))
    monkeypatch.setenv("USERPROFILE", str(profile))

    assert resolve_agent_skill_source() == packaged.resolve()
    assert agent_skill_destination() == profile / ".agents" / "skills" / "adh"


def test_agent_install_rolls_back_mcp_config_when_probe_fails(tmp_path: Path, monkeypatch) -> None:
    source = _skill(tmp_path)
    destination = tmp_path / ".agents" / "skills" / "adh"
    destination.mkdir(parents=True)
    original_skill = destination / "original.md"
    original_skill.write_text("original", encoding="utf-8")
    executable = tmp_path / "adh.exe"
    executable.write_bytes(b"test")
    config = tmp_path / "config.toml"
    config.write_text("original-config\n", encoding="utf-8")

    def fail_probe(path: Path, **_: object) -> dict[str, object]:
        path.write_text("changed-config\n", encoding="utf-8")
        return {"ok": False, "restart_required": True}

    monkeypatch.setattr(agent_install, "install_mcp_config", fail_probe)

    result = install_agent_integration(
        config,
        executable=executable,
        skill_source=source,
        skill_destination=destination,
    )

    assert result["ok"] is False
    assert result["rolled_back"] is True
    assert config.read_text(encoding="utf-8") == "original-config\n"
    assert original_skill.read_text(encoding="utf-8") == "original"
    assert not (destination / "SKILL.md").exists()
    assert not list(destination.parent.glob("adh.staging-*"))


def test_install_agent_cli_is_client_generic() -> None:
    args = build_parser().parse_args(
        ["install", "agent", "--client", "claude", "--scope", "project", "--no-probe"]
    )

    assert args.install_command == "agent"
    assert args.client == "claude"
    assert args.scope == "project"
    assert args.no_probe is True
