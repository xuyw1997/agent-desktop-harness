from __future__ import annotations

import json
import re
from pathlib import Path


_WORKSPACE_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.-]*")


def init_rpa_workspace(out: Path, name: str) -> dict:
    """Create neutral files for an agent-authored RPA workspace.

    This intentionally does not inspect a session or infer any workflow step.
    """

    if not _WORKSPACE_NAME.fullmatch(name):
        return {"ok": False, "error": "invalid_workspace_name", "name": name}
    if out.exists() and (not out.is_dir() or any(out.iterdir())):
        return {"ok": False, "error": "workspace_not_empty", "out": str(out.resolve())}

    testdata = out / "testdata"
    testdata.mkdir(parents=True, exist_ok=True)
    files = {
        out / "task.robot": (
            "*** Settings ***\n"
            "# Agent: declare ADHLibrary and resources here.\n\n"
            "*** Tasks ***\n"
            "# Agent: write, validate, run, and debug the RPA task here.\n"
        ),
        out / "variables.schema.json": json.dumps(
            {
                "$schema": "https://json-schema.org/draft/2020-12/schema",
                "title": name,
                "type": "object",
                "properties": {},
                "additionalProperties": False,
            },
            indent=2,
        )
        + "\n",
        out / "defaults.yaml": "# Agent: add non-secret defaults only.\n",
        out / "README.md": (
            f"# {name}\n\n"
            "This workspace is authored and debugged by an agent. ADH did not "
            "generate business steps from a session.\n"
        ),
        testdata / "sample-input.json": "{}\n",
    }
    for path, content in files.items():
        path.write_text(content, encoding="utf-8")
    return {
        "ok": True,
        "out": str(out.resolve()),
        "name": name,
        "created": [str(path.resolve()) for path in files],
        "business_steps_generated": False,
    }


def validate_robot(path: Path) -> dict:
    if not path.exists():
        return {"ok": False, "error": "file_not_found", "path": str(path)}
    robot_files = sorted(path.rglob("*.robot")) if path.is_dir() else [path]
    if not robot_files:
        return {"ok": False, "error": "robot_source_not_found", "path": str(path.resolve())}

    issues = []
    has_tasks = False
    for robot_file in robot_files:
        text = robot_file.read_text(encoding="utf-8")
        has_tasks = has_tasks or "*** Tasks ***" in text
        if "element_index" in text or "snapshot_id" in text or "snap_" in text:
            issues.append(f"ephemeral_element_reference:{robot_file.name}")
    if not has_tasks:
        issues.append("missing_tasks_section")
    return {
        "ok": not issues,
        "issues": issues,
        "path": str(path.resolve()),
        "robot_files": [str(item.resolve()) for item in robot_files],
        "source_author": "agent",
    }
