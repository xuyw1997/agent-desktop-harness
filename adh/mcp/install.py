from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path
from typing import Any

from .server import TOOL_NAMES


_BEGIN = "# BEGIN ADH MCP (managed by `adh install mcp`)"
_END = "# END ADH MCP"
_HEADER = re.compile(r"^\s*\[\s*([^]]+)\s*]\s*(?:#.*)?$")


def install_mcp_config(
    path: Path | None = None,
    *,
    client: str = "codex",
    scope: str = "user",
    executable: Path | None = None,
    probe: bool = True,
) -> dict[str, Any]:
    command = resolve_adh_executable(executable)
    if client == "codex":
        config = path or codex_config_path(scope)
        updated = _write_codex_config(config, command)
    elif client == "claude":
        config = path or claude_config_path()
        updated = _write_claude_config(config, command)
    else:
        raise ValueError("client must be 'codex' or 'claude'")
    result = mcp_status(
        config,
        client=client,
        scope=scope,
        executable=command,
        probe=probe,
    )
    result["updated"] = updated
    result["restart_required"] = updated
    return result


def mcp_status(
    path: Path | None = None,
    *,
    client: str = "codex",
    scope: str = "user",
    executable: Path | None = None,
    probe: bool = True,
) -> dict[str, Any]:
    command = resolve_adh_executable(executable)
    config = path or (codex_config_path(scope) if client == "codex" else claude_config_path())
    configured_command: str | None = None
    configured_args: list[str] | None = None
    enabled = False
    config_error: str | None = None
    try:
        if client == "codex":
            document = tomllib.loads(config.read_text(encoding="utf-8")) if config.is_file() else {}
            server = document.get("mcp_servers", {}).get("adh", {})
        elif client == "claude":
            document = json.loads(config.read_text(encoding="utf-8")) if config.is_file() else {}
            server = document.get("mcpServers", {}).get("adh", {})
        else:
            raise ValueError("client must be 'codex' or 'claude'")
        if isinstance(server, dict):
            value = server.get("command")
            configured_command = str(value) if value is not None else None
            args = server.get("args")
            configured_args = [str(item) for item in args] if isinstance(args, list) else None
            enabled = bool(server.get("enabled", True))
    except (OSError, ValueError, tomllib.TOMLDecodeError, json.JSONDecodeError) as exc:
        config_error = str(exc)
    expected_command = str(command)
    configured = (
        config_error is None
        and configured_command is not None
        and Path(configured_command).resolve() == command
        and configured_args == ["mcp"]
        and enabled
    )
    probe_result: dict[str, Any] = {
        "ok": False,
        "inventory": [],
        "error": "probe_skipped",
    }
    if probe:
        try:
            probe_result = probe_mcp_server(command)
        except (OSError, ValueError, subprocess.SubprocessError) as exc:
            probe_result = {"ok": False, "inventory": [], "error": str(exc)}
    inventory_ready = tuple(probe_result.get("inventory", ())) == TOOL_NAMES if probe else True
    ok = configured and (bool(probe_result.get("ok")) and inventory_ready if probe else True)
    return {
        "ok": ok,
        "client": client,
        "scope": scope,
        "config_path": str(config),
        "configured": configured,
        "config_error": config_error,
        "command": expected_command,
        "args": ["mcp"],
        "enabled": enabled,
        "probe": probe_result,
        "expected_inventory": list(TOOL_NAMES),
        "restart_required": False,
    }


def probe_mcp_server(executable: Path, *, timeout_seconds: float = 15.0) -> dict[str, Any]:
    requests = [
        {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "adh-probe", "version": "0.1.10"},
            },
        },
        {"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}},
    ]
    payload = "".join(json.dumps(item, separators=(",", ":")) + "\n" for item in requests)
    creationflags = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0
    completed = subprocess.run(
        [str(executable), "mcp"],
        input=payload,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        timeout=timeout_seconds,
        check=False,
        creationflags=creationflags,
    )
    if completed.returncode != 0:
        raise OSError(f"MCP server exited with {completed.returncode}: {completed.stderr.strip()}")
    responses = [json.loads(line) for line in completed.stdout.splitlines() if line.strip()]
    tools_response = next((item for item in responses if item.get("id") == 2), None)
    if not isinstance(tools_response, dict):
        raise ValueError("MCP tools/list probe returned no correlated response")
    tools = tools_response.get("result", {}).get("tools", [])
    inventory = [str(tool.get("name")) for tool in tools if isinstance(tool, dict)]
    return {
        "ok": tuple(inventory) == TOOL_NAMES,
        "inventory": inventory,
        "error": None if tuple(inventory) == TOOL_NAMES else "tool_inventory_mismatch",
    }


def resolve_adh_executable(executable: Path | None = None) -> Path:
    candidates: list[Path] = []
    if executable is not None:
        candidates.append(executable)
    install_root = os.environ.get("ADH_INSTALL_ROOT")
    if install_root:
        candidates.append(Path(install_root) / ("adh.exe" if os.name == "nt" else "adh"))
    found = shutil.which("adh")
    if found:
        candidates.append(Path(found))
    argv0 = Path(sys.argv[0])
    if argv0.name.lower() in {"adh", "adh.exe"}:
        candidates.append(argv0)
    for candidate in candidates:
        resolved = candidate.expanduser().resolve()
        if resolved.is_file():
            return resolved
    raise OSError("cannot locate the installed ADH executable; pass an explicit executable")


def codex_config_path(scope: str) -> Path:
    if scope == "project":
        return Path.cwd() / ".codex" / "config.toml"
    if scope != "user":
        raise ValueError("scope must be 'user' or 'project'")
    home = os.environ.get("USERPROFILE") or str(Path.home())
    return Path(home) / ".codex" / "config.toml"


def claude_config_path() -> Path:
    app_data = os.environ.get("APPDATA")
    if not app_data:
        raise OSError("APPDATA is not set; pass --config explicitly")
    return Path(app_data) / "Claude" / "claude_desktop_config.json"


def _write_codex_config(path: Path, command: Path) -> bool:
    original = path.read_text(encoding="utf-8") if path.is_file() else ""
    without_managed = _remove_managed_block(original)
    without_server = _remove_codex_server_sections(without_managed)
    block = "\n".join(
        [
            _BEGIN,
            "[mcp_servers.adh]",
            f"command = {json.dumps(str(command), ensure_ascii=False)}",
            'args = ["mcp"]',
            "enabled = true",
            "startup_timeout_sec = 20",
            "tool_timeout_sec = 300",
            _END,
        ]
    )
    updated = without_server.rstrip() + ("\n\n" if without_server.strip() else "") + block + "\n"
    tomllib.loads(updated)
    if updated == original:
        return False
    _atomic_write(path, updated)
    return True


def _remove_managed_block(value: str) -> str:
    pattern = re.compile(re.escape(_BEGIN) + r".*?" + re.escape(_END) + r"\s*", re.DOTALL)
    return pattern.sub("", value)


def _remove_codex_server_sections(value: str) -> str:
    lines = value.splitlines(keepends=True)
    output: list[str] = []
    skipping = False
    for line in lines:
        match = _HEADER.match(line.rstrip("\r\n"))
        if match:
            header = re.sub(r"[\"']", "", match.group(1).replace(" ", ""))
            if header == "mcp_servers.adh" or header.startswith("mcp_servers.adh."):
                skipping = True
                continue
            skipping = False
        if not skipping:
            output.append(line)
    return "".join(output)


def _write_claude_config(path: Path, command: Path) -> bool:
    config: dict[str, Any] = {}
    if path.is_file():
        value = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(value, dict):
            raise ValueError("MCP client config must be a JSON object")
        config = value
    servers = config.setdefault("mcpServers", {})
    if not isinstance(servers, dict):
        raise ValueError("mcpServers must be a JSON object")
    servers["adh"] = {"command": str(command), "args": ["mcp"]}
    updated = json.dumps(config, indent=2, ensure_ascii=False) + "\n"
    original = path.read_text(encoding="utf-8") if path.is_file() else ""
    if updated == original:
        return False
    _atomic_write(path, updated)
    return True


def _atomic_write(path: Path, value: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(value, encoding="utf-8", newline="\n")
    temporary.replace(path)


__all__ = [
    "claude_config_path",
    "codex_config_path",
    "install_mcp_config",
    "mcp_status",
    "probe_mcp_server",
    "resolve_adh_executable",
]
