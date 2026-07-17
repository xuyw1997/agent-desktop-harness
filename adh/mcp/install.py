from __future__ import annotations

import json
import os
import sys
from pathlib import Path
from typing import Any


def install_mcp_config(path: Path | None = None) -> dict[str, Any]:
    if path is None:
        app_data = os.environ.get("APPDATA")
        if not app_data:
            raise OSError("APPDATA is not set; pass --config explicitly")
        path = Path(app_data) / "Claude" / "claude_desktop_config.json"
    config: dict[str, Any] = {}
    if path.is_file():
        value = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(value, dict):
            raise ValueError("MCP client config must be a JSON object")
        config = value
    executable = Path(sys.argv[0]).resolve()
    servers = config.setdefault("mcpServers", {})
    if not isinstance(servers, dict):
        raise ValueError("mcpServers must be a JSON object")
    servers["adh"] = {"command": str(executable), "args": ["mcp"]}
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(config, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    temporary.replace(path)
    return {"ok": True, "path": str(path), "server": "adh", "command": str(executable), "args": ["mcp"]}


__all__ = ["install_mcp_config"]
