from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import uuid
from pathlib import Path

from jsonschema import Draft202012Validator
from jsonschema.exceptions import SchemaError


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


def _robot_bootstrap() -> str:
    package_root = Path(__file__).resolve().parent.parent
    return (
        "import os,sys;"
        "sys.path.insert(0,os.path.join(os.path.dirname(sys.executable),'base-packages'));"
        f"sys.path.insert(0,{str(package_root)!r});"
        "from robot import run_cli;run_cli(sys.argv[1:])"
    )


def _load_and_validate_variables(
    root: Path,
    variables: Path | None,
) -> tuple[dict | None, list[str]]:
    issues: list[str] = []
    schema_path = root / "variables.schema.json"
    schema: dict | None = None
    if schema_path.is_file():
        try:
            loaded_schema = json.loads(schema_path.read_text(encoding="utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            issues.append("invalid_variables_schema_json")
        else:
            if not isinstance(loaded_schema, dict):
                issues.append("invalid_variables_schema_contract")
            else:
                schema = loaded_schema
                try:
                    Draft202012Validator.check_schema(schema)
                except SchemaError:
                    issues.append("invalid_variables_schema")
                if (
                    schema.get("type") != "object"
                    or schema.get("additionalProperties") is not False
                ):
                    issues.append("invalid_variables_schema_contract")
    elif variables is not None:
        issues.append("variables_schema_not_found")

    if variables is None:
        return schema, issues
    if not variables.is_file():
        issues.append("variables_file_not_found")
        return schema, issues
    try:
        values = json.loads(variables.read_text(encoding="utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError):
        issues.append("invalid_variables_json")
        return schema, issues
    if not isinstance(values, dict):
        issues.append("invalid_variables_contract")
        return schema, issues
    if schema is not None and "invalid_variables_schema" not in issues:
        validator = Draft202012Validator(schema)
        errors = sorted(
            validator.iter_errors(values),
            key=lambda item: list(item.absolute_path),
        )
        for error in errors:
            location = ".".join(str(item) for item in error.absolute_path) or "$"
            issues.append(f"variables_schema_violation:{location}:{error.validator}")
    return schema, issues


def _resolve_output_scope(
    output_dir: Path,
    output_root: Path | None,
) -> tuple[Path, Path, bool]:
    allowed_root = (Path.cwd() if output_root is None else output_root).resolve()
    resolved_output = (
        (allowed_root / output_dir).resolve()
        if not output_dir.is_absolute()
        else output_dir.resolve()
    )
    try:
        resolved_output.relative_to(allowed_root)
    except ValueError:
        return resolved_output, allowed_root, False
    return resolved_output, allowed_root, True


def validate_robot(
    path: Path,
    *,
    variables: Path | None = None,
    output_dir: Path | None = None,
    output_root: Path | None = None,
) -> dict:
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
    _, variable_issues = _load_and_validate_variables(root, variables)
    issues.extend(variable_issues)
    diagnostics: dict[str, object] = {}
    if output_dir is not None:
        resolved_output, allowed_root, output_in_scope = _resolve_output_scope(
            output_dir, output_root
        )
        diagnostics["output_dir"] = str(resolved_output)
        diagnostics["output_root"] = str(allowed_root)
        if not output_in_scope:
            issues.append("output_out_of_scope")
    if not issues:
        command = [
            sys.executable,
            "-I",
            "-c",
            _robot_bootstrap(),
            "--dryrun",
            "--output",
            "NONE",
            "--log",
            "NONE",
            "--report",
            "NONE",
        ]
        if variables is not None:
            command.extend(["--variablefile", str(variables.resolve())])
        command.append(str(path.resolve()))
        try:
            completed = subprocess.run(
                command,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                check=False,
                timeout=120,
            )
        except subprocess.TimeoutExpired as error:
            issues.append("robot_dry_run_timeout")
            diagnostics["robot_dry_run_timeout_seconds"] = 120
            diagnostics["robot_dry_run_stdout"] = str(error.stdout or "")[-8000:]
            diagnostics["robot_dry_run_stderr"] = str(error.stderr or "")[-8000:]
            completed = None
        if completed is None:
            return {
                "ok": False,
                "issues": issues,
                "path": str(path.resolve()),
                "robot_files": [str(item.resolve()) for item in robot_files],
                "source_author": "agent",
                "diagnostics": diagnostics,
            }
        diagnostics["robot_dry_run_exit_code"] = completed.returncode
        if completed.returncode != 0:
            issues.append("robot_dry_run_failed")
            diagnostics["robot_dry_run_stdout"] = completed.stdout[-8000:]
            diagnostics["robot_dry_run_stderr"] = completed.stderr[-8000:]
    return {
        "ok": not issues,
        "issues": issues,
        "path": str(path.resolve()),
        "robot_files": [str(item.resolve()) for item in robot_files],
        "source_author": "agent",
        "diagnostics": diagnostics,
    }

def run_robot(
    path: Path,
    *,
    variables: Path | None = None,
    output_dir: Path = Path("out"),
    output_root: Path | None = None,
) -> dict:
    validation = validate_robot(
        path,
        variables=variables,
        output_dir=output_dir,
        output_root=output_root,
    )
    if not validation["ok"]:
        return {"ok": False, "error": "validation_failed", "validation": validation}
    output_dir, allowed_output_root, _ = _resolve_output_scope(output_dir, output_root)
    output_dir.mkdir(parents=True, exist_ok=True)
    run_id = f"rpa-{uuid.uuid4()}"
    event_path = output_dir / "adh-rpa-events.jsonl"
    summary_path = output_dir / "adh-rpa-run.json"
    command = [
        sys.executable,
        "-I",
        "-c",
        _robot_bootstrap(),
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
    try:
        completed = subprocess.run(
            command,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            check=False,
            env=environment,
            timeout=300,
        )
    except subprocess.TimeoutExpired as error:
        completed = subprocess.CompletedProcess(
            command,
            124,
            stdout=str(error.stdout or ""),
            stderr=str(error.stderr or "") + "\nRPA run exceeded the fixed 300 second timeout.",
        )
    evidence_path = output_dir / "adh-rpa-evidence.json"
    evidence = {}
    if evidence_path.is_file():
        try:
            evidence = json.loads(evidence_path.read_text(encoding="utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            evidence = {}
    if not evidence and event_path.is_file():
        completed_actions = 0
        failed_actions = 0
        try:
            for line in event_path.read_text(encoding="utf-8").splitlines():
                event = json.loads(line).get("event")
                completed_actions += event == "robot.action.end"
                failed_actions += event == "robot.action.error"
        except (UnicodeDecodeError, json.JSONDecodeError):
            completed_actions = 0
            failed_actions = 0
        evidence = {
            "completed_action_count": completed_actions,
            "failed_action_count": failed_actions,
            "has_side_effects": completed_actions > 0,
            "partial_effects": completed.returncode != 0 and completed_actions > 0,
            "failure_artifacts": [],
            "cleanup": [],
        }
    summary_path.write_text(
        json.dumps(
            {
                "schema_version": 1,
                "run_id": run_id,
                "source_author": "agent",
                "status": (
                    "passed"
                    if completed.returncode == 0
                    else "timeout"
                    if completed.returncode == 124
                    else "failed"
                ),
                "exit_code": completed.returncode,
                "source": str(path.resolve()),
                "variables": None if variables is None else str(variables.resolve()),
                "output_root": str(allowed_output_root),
                "completed_action_count": int(evidence.get("completed_action_count", 0)),
                "has_side_effects": bool(evidence.get("has_side_effects", False)),
                "partial_effects": bool(evidence.get("partial_effects", False)),
                "failure_artifacts": evidence.get("failure_artifacts", []),
                "cleanup": evidence.get("cleanup", []),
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
            "adh-rpa-evidence.json",
            "final-screenshot.bmp",
        )
        if (output_dir / name).is_file()
    }
    return {
        "ok": completed.returncode == 0,
        "status": (
            "passed"
            if completed.returncode == 0
            else "timeout"
            if completed.returncode == 124
            else "failed"
        ),
        "exit_code": completed.returncode,
        "source_author": "agent",
        "run_id": run_id,
        "path": str(path.resolve()),
        "output_dir": str(output_dir),
        "output_root": str(allowed_output_root),
        "artifacts": artifacts,
        "completed_action_count": int(evidence.get("completed_action_count", 0)),
        "has_side_effects": bool(evidence.get("has_side_effects", False)),
        "partial_effects": bool(evidence.get("partial_effects", False)),
        "failure_artifacts": evidence.get("failure_artifacts", []),
        "cleanup": evidence.get("cleanup", []),
        "stdout": completed.stdout,
        "stderr": completed.stderr,
    }
