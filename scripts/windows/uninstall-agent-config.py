"""Remove only ADH integrations, preserving and backing up other configuration."""
from __future__ import annotations

import argparse
import copy
import json
import os
from pathlib import Path
import re
import shutil
import tempfile
import tomllib


def clean_config(path: Path) -> str | None:
    original = path.read_text(encoding="utf-8-sig")
    if path.suffix == ".json":
        before = json.loads(original)
        after = copy.deepcopy(before)
        servers = after.get("mcpServers", {})
        if "adh" not in servers:
            return None
        del servers["adh"]
        return json.dumps(after, indent=2, ensure_ascii=False) + "\n"

    before = tomllib.loads(original)
    expected = copy.deepcopy(before)
    servers = expected.get("mcp_servers", {})
    if "adh" not in servers:
        return None
    del servers["adh"]
    # The repository installer writes ordinary TOML tables. Preserve all other
    # text, then parse both documents to prove no other settings changed.
    output: list[str] = []
    skipping = False
    for line in original.splitlines(keepends=True):
        if line.strip() in {
            "# BEGIN ADH MCP (managed by `adh install mcp`)",
            "# END ADH MCP",
        }:
            continue
        match = re.match(r"^\s*\[([^\[\]]+)\]\s*(?:#.*)?$", line.rstrip())
        if match:
            header = re.sub(r"[\"'\s]", "", match.group(1))
            skipping = header == "mcp_servers.adh" or header.startswith("mcp_servers.adh.")
        elif re.match(r"^\s*\[\[", line):
            skipping = False
        if not skipping:
            output.append(line)
    result = "".join(output)
    actual = tomllib.loads(result)
    for document in (expected, actual):
        if document.get("mcp_servers") == {}:
            document.pop("mcp_servers")
    if actual != expected:
        raise ValueError(f"Cannot safely remove ADH without changing other settings: {path}")
    return result


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--backup", type=Path, required=True)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("paths", nargs="*", type=Path)
    args = parser.parse_args()
    updates = []
    for path in dict.fromkeys(args.paths):
        if not path.exists():
            continue
        if path.is_symlink() or any(p.is_symlink() or p.is_junction() for p in path.parents):
            raise ValueError(f"Refusing linked configuration path: {path}")
        updated = clean_config(path)
        if updated is not None:
            updates.append((path, updated))
    # Validate every document before changing any document.
    for index, (path, updated) in enumerate(updates):
        print(f"{'Would update' if args.check else 'Updating'}: {path}")
        if args.check:
            continue
        args.backup.mkdir(parents=True, exist_ok=True)
        shutil.copy2(path, args.backup / f"{index}-{path.name}.bak")
        descriptor, temporary = tempfile.mkstemp(prefix="adh-uninstall-", dir=path.parent)
        try:
            with os.fdopen(descriptor, "w", encoding="utf-8", newline="") as stream:
                stream.write(updated)
            os.replace(temporary, path)
        finally:
            Path(temporary).unlink(missing_ok=True)


if __name__ == "__main__":
    main()
