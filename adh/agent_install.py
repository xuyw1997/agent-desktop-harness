from __future__ import annotations

import os
import re
import shutil
import uuid
from hashlib import sha256
from pathlib import Path
from typing import Any

from .mcp.install import (
    claude_config_path,
    codex_config_path,
    install_mcp_config,
    resolve_adh_executable,
)


_SKILL_RESOURCE = re.compile(
    r"`((?:references/[A-Za-z0-9._/-]+\.md)|(?:subskills/[a-z0-9-]+/SKILL\.md))`"
)


def install_agent_integration(
    path: Path | None = None,
    *,
    client: str = "codex",
    scope: str = "user",
    executable: Path | None = None,
    probe: bool = True,
    skill_source: Path | None = None,
    skill_destination: Path | None = None,
) -> dict[str, Any]:
    """Install the shared ADH skill and one agent host's MCP configuration."""

    staging: Path | None = None
    try:
        source = resolve_agent_skill_source(skill_source, executable=executable)
        destination = skill_destination or agent_skill_destination()
        required = validate_agent_skill(source)
        staging = _stage_agent_skill(source, destination)
        config = path or _client_config_path(client, scope)
        config_existed = config.is_file()
        config_before = config.read_bytes() if config_existed else None
    except (OSError, ValueError) as exc:
        if staging is not None:
            _discard_staging(staging)
        return _failure("agent_install_preparation_failed", exc)

    try:
        mcp = install_mcp_config(
            config,
            client=client,
            scope=scope,
            executable=executable,
            probe=probe,
        )
    except (OSError, ValueError) as exc:
        _restore_file(config, existed=config_existed, value=config_before)
        _discard_staging(staging)
        return _failure("mcp_install_failed", exc, rolled_back=True)

    if not mcp.get("ok"):
        if mcp.get("updated", True):
            _restore_file(config, existed=config_existed, value=config_before)
        _discard_staging(staging)
        return {
            "ok": False,
            "error": "mcp_install_failed",
            "message": "MCP configuration or inventory probe failed; no agent skill was installed.",
            "rolled_back": True,
            "skill": {"ok": False, "installed": False, "destination": str(destination)},
            "mcp": mcp,
            "restart_required": False,
        }

    try:
        replaced, skill_updated = _activate_agent_skill(staging, destination)
    except OSError as exc:
        if mcp.get("updated", True):
            _restore_file(config, existed=config_existed, value=config_before)
        _discard_staging(staging)
        return _failure("skill_install_failed", exc, rolled_back=True, mcp=mcp)

    return {
        "ok": True,
        "skill": {
            "ok": True,
            "installed": True,
            "updated": skill_updated,
            "source": str(source),
            "destination": str(destination),
            "replaced": replaced,
            "required_files": required,
        },
        "mcp": mcp,
        "restart_required": skill_updated or bool(mcp.get("restart_required")),
    }


def resolve_agent_skill_source(
    source: Path | None = None,
    *,
    executable: Path | None = None,
) -> Path:
    if source is not None:
        return source.expanduser().resolve()
    if install_root := os.environ.get("ADH_INSTALL_ROOT"):
        return (Path(install_root) / "skills" / "adh").resolve()
    try:
        command = resolve_adh_executable(executable)
    except OSError:
        command = None
    if command is not None:
        return (command.parent / "skills" / "adh").resolve()
    checkout_source = Path(__file__).resolve().parents[1] / "skills" / "adh"
    if checkout_source.is_dir():
        return checkout_source.resolve()
    raise OSError("cannot locate the packaged ADH skill under the installed ADH root")


def agent_skill_destination() -> Path:
    home = os.environ.get("USERPROFILE") or str(Path.home())
    return Path(home) / ".agents" / "skills" / "adh"


def validate_agent_skill(source: Path) -> list[str]:
    source = source.resolve()
    skill = source / "SKILL.md"
    if not skill.is_file():
        raise OSError(f"the packaged ADH skill is missing SKILL.md: {source}")
    text = skill.read_text(encoding="utf-8")
    required = ["SKILL.md", *sorted(set(_SKILL_RESOURCE.findall(text)))]
    missing: list[str] = []
    for relative in required:
        if ".." in Path(relative).parts:
            missing.append(relative)
            continue
        candidate = (source / relative).resolve()
        if source not in candidate.parents or not candidate.is_file():
            missing.append(relative)
    if missing:
        raise OSError(f"the packaged ADH skill is incomplete; missing: {missing}")
    return required


def _client_config_path(client: str, scope: str) -> Path:
    if client == "codex":
        return codex_config_path(scope)
    if client == "claude":
        return claude_config_path()
    raise ValueError("client must be 'codex' or 'claude'")


def _stage_agent_skill(source: Path, destination: Path) -> Path:
    destination.parent.mkdir(parents=True, exist_ok=True)
    staging = destination.with_name(f"{destination.name}.staging-{uuid.uuid4().hex}")
    shutil.copytree(source, staging)
    return staging


def _activate_agent_skill(staging: Path, destination: Path) -> tuple[bool, bool]:
    if destination.is_symlink():
        raise OSError(f"agent skill destination must not be a symbolic link: {destination}")
    if destination.exists() and not destination.is_dir():
        raise OSError(f"agent skill destination is not a directory: {destination}")
    if destination.is_dir() and _tree_digest(staging) == _tree_digest(destination):
        _discard_staging(staging)
        return False, False
    replaced = destination.is_dir()
    backup = destination.with_name(f"{destination.name}.backup-{uuid.uuid4().hex}")
    if replaced:
        destination.replace(backup)
    try:
        staging.replace(destination)
    except OSError:
        if replaced and backup.is_dir() and not destination.exists():
            backup.replace(destination)
        raise
    if backup.is_dir():
        try:
            shutil.rmtree(backup)
        except OSError:
            # The new skill is already active. A stale backup is safer than
            # reporting a failed transaction after both intended writes commit.
            pass
    return replaced, True


def _tree_digest(root: Path) -> str:
    digest = sha256()
    for path in sorted(root.rglob("*"), key=lambda item: item.relative_to(root).as_posix()):
        relative = path.relative_to(root).as_posix().encode("utf-8")
        if path.is_dir():
            digest.update(b"D\0" + relative + b"\0")
            continue
        if not path.is_file():
            raise OSError(f"agent skill contains an unsupported filesystem entry: {path}")
        digest.update(b"F\0" + relative + b"\0")
        with path.open("rb") as handle:
            for chunk in iter(lambda: handle.read(1024 * 1024), b""):
                digest.update(chunk)
        digest.update(b"\0")
    return digest.hexdigest()


def _restore_file(path: Path, *, existed: bool, value: bytes | None) -> None:
    if existed:
        if value is None:
            raise ValueError("the original config snapshot is missing")
        path.parent.mkdir(parents=True, exist_ok=True)
        temporary = path.with_name(f"{path.name}.rollback-{uuid.uuid4().hex}")
        temporary.write_bytes(value)
        temporary.replace(path)
    elif path.exists():
        path.unlink()


def _discard_staging(staging: Path) -> None:
    if staging.is_dir():
        shutil.rmtree(staging)


def _failure(
    code: str,
    error: Exception,
    *,
    rolled_back: bool = False,
    mcp: dict[str, Any] | None = None,
) -> dict[str, Any]:
    result: dict[str, Any] = {
        "ok": False,
        "error": code,
        "message": str(error),
        "rolled_back": rolled_back,
        "restart_required": False,
    }
    if mcp is not None:
        result["mcp"] = mcp
    return result


__all__ = [
    "agent_skill_destination",
    "install_agent_integration",
    "resolve_agent_skill_source",
    "validate_agent_skill",
]
