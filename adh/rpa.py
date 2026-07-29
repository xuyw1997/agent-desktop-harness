from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import uuid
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
        normalized = text.casefold()
        if "element_index" in normalized or "snapshot_id" in normalized or "snap_" in normalized:
            issues.append(f"ephemeral_element_reference:{robot_file.name}")
        if "click point" in normalized and "# adh: allow-coordinate" not in normalized:
            issues.append(f"undeclared_coordinate:{robot_file.name}")
        if re.search(r"(?i)(password|secret|api[_-]?key|token)\s*[:=]\s*[^\s#]+", text):
            issues.append(f"possible_secret:{robot_file.name}")
    if not has_tasks:
        issues.append("missing_tasks_section")
    root = path if path.is_dir() else path.parent
    schema_path = root / "variables.schema.json"
    if schema_path.is_file():
        try:
            schema = json.loads(schema_path.read_text(encoding="utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            issues.append("invalid_variables_schema_json")
        else:
            if schema.get("type") != "object" or schema.get("additionalProperties") is not False:
                issues.append("invalid_variables_schema_contract")
    return {
        "ok": not issues,
        "issues": issues,
        "path": str(path.resolve()),
        "robot_files": [str(item.resolve()) for item in robot_files],
        "source_author": "agent",
    }

def run_robot(
    path: Path,
    *,
    variables: Path | None = None,
    output_dir: Path = Path("out"),
) -> dict:
    validation = validate_robot(path)
    if not validation["ok"]:
        return {"ok": False, "error": "validation_failed", "validation": validation}
    if variables is not None and not variables.is_file():
        return {"ok": False, "error": "variables_file_not_found", "path": str(variables)}
    output_dir = output_dir.resolve()
    output_dir.mkdir(parents=True, exist_ok=True)
    package_root = Path(__file__).resolve().parent.parent
    bootstrap = (
        "import os,sys;"
        "sys.path.insert(0,os.path.join(os.path.dirname(sys.executable),'base-packages'));"
        f"sys.path.insert(0,{str(package_root)!r});"
        "from robot import run_cli;run_cli(sys.argv[1:])"
    )
    run_id = f"rpa-{uuid.uuid4()}"
    event_path = output_dir / "adh-rpa-events.jsonl"
    summary_path = output_dir / "adh-rpa-run.json"
    command = [
        sys.executable,
        "-I",
        "-c",
        bootstrap,
        "--outputdir",
        str(output_dir),
        "--listener",
        "adh.robot.listener.RpaListener",
    ]
    if variables is not None:
        command.extend(["--variablefile", str(variables.resolve())])
    command.append(str(path.resolve()))
    environment = os.environ.copy()
    environment["ADH_RPA_RUN_ID"] = run_id
    environment["ADH_RPA_EVENT_PATH"] = str(event_path)
    environment["ADH_RPA_OUTPUT_DIR"] = str(output_dir)
    completed = subprocess.run(
        command,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
        env=environment,
    )
    summary_path.write_text(
        json.dumps(
            {
                "schema_version": 1,
                "run_id": run_id,
                "source_author": "agent",
                "status": "passed" if completed.returncode == 0 else "failed",
                "exit_code": completed.returncode,
                "source": str(path.resolve()),
                "variables": None if variables is None else str(variables.resolve()),
            },
            ensure_ascii=False,
            indent=2,
            sort_keys=True,
        )
        + "\n",
        encoding="utf-8",
    )
    artifacts = {
        name: str((output_dir / name).resolve())
        for name in (
            "output.xml",
            "log.html",
            "report.html",
            "adh-rpa-events.jsonl",
            "adh-rpa-run.json",
            "final-screenshot.bmp",
        )
        if (output_dir / name).is_file()
    }
    return {
        "ok": completed.returncode == 0,
        "status": "passed" if completed.returncode == 0 else "failed",
        "exit_code": completed.returncode,
        "source_author": "agent",
        "run_id": run_id,
        "path": str(path.resolve()),
        "output_dir": str(output_dir),
        "artifacts": artifacts,
        "stdout": completed.stdout,
        "stderr": completed.stderr,
    }
