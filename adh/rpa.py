from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import uuid
from collections.abc import Sequence
from datetime import datetime, timezone
from pathlib import Path
from typing import TypedDict

from jsonschema import Draft202012Validator
from jsonschema.exceptions import SchemaError

from .execution_diagnostics import diagnostics_for_rpa, event_kind, read_events
from .ipc.windows_locator import resolve_endpoint
from .rpa_source_health import scan_rpa_source_health


_WORKSPACE_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.-]*")


class _RpaSelection(TypedDict):
    task: str | None
    include_tags: list[str]
    exclude_tags: list[str]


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


def _rpa_run_output_dir(base: Path, run_id: str, started_at: datetime) -> Path:
    instant = started_at.astimezone(timezone.utc)
    milliseconds = instant.microsecond // 1000
    name = f"{instant:%Y%m%dT%H%M%S}.{milliseconds:03d}Z-{run_id}"
    return (
        base
        / f"{instant.year:04}"
        / f"{instant.month:02}"
        / f"{instant.day:02}"
        / name
    )


def _normalize_selection(
    task: str | None,
    include_tags: Sequence[str] | None,
    exclude_tags: Sequence[str] | None,
) -> tuple[_RpaSelection, list[str]]:
    issues: list[str] = []
    normalized_task: str | None = None
    if task is not None:
        if not isinstance(task, str) or not task.strip():
            issues.append("invalid_task_selector")
        else:
            normalized_task = task.strip()

    def normalize_tags(values: Sequence[str] | None, issue: str) -> list[str]:
        if values is None:
            return []
        if isinstance(values, (str, bytes)):
            issues.append(issue)
            return []
        try:
            candidates = list(values)
        except TypeError:
            issues.append(issue)
            return []
        result: list[str] = []
        for value in candidates:
            if not isinstance(value, str) or not value.strip():
                issues.append(issue)
                return []
            normalized = value.strip()
            if normalized not in result:
                result.append(normalized)
        return result

    selection: _RpaSelection = {
        "task": normalized_task,
        "include_tags": normalize_tags(include_tags, "invalid_include_tags"),
        "exclude_tags": normalize_tags(exclude_tags, "invalid_exclude_tags"),
    }
    return selection, issues


def _selection_arguments(selection: _RpaSelection) -> list[str]:
    arguments: list[str] = []
    task = selection["task"]
    if isinstance(task, str):
        arguments.extend(["--task", task])
    for tag in selection["include_tags"]:
        arguments.extend(["--include", str(tag)])
    for tag in selection["exclude_tags"]:
        arguments.extend(["--exclude", str(tag)])
    return arguments


def validate_robot(
    path: Path,
    *,
    variables: Path | None = None,
    output_dir: Path | None = None,
    output_root: Path | None = None,
    task: str | None = None,
    include_tags: Sequence[str] | None = None,
    exclude_tags: Sequence[str] | None = None,
) -> dict:
    if not path.exists():
        return {"ok": False, "error": "file_not_found", "path": str(path)}
    robot_files = sorted(path.rglob("*.robot")) if path.is_dir() else [path]
    if not robot_files:
        return {"ok": False, "error": "robot_source_not_found", "path": str(path.resolve())}

    selection, selection_issues = _normalize_selection(task, include_tags, exclude_tags)
    issues = list(selection_issues)
    warnings: list[str] = []
    root = path if path.is_dir() else path.parent
    excluded_roots: tuple[Path, ...] = ()
    if output_dir is not None:
        resolved_output, _, _ = _resolve_output_scope(output_dir, output_root)
        excluded_roots = (resolved_output,)
    source_health = scan_rpa_source_health(
        path,
        variables=variables,
        excluded_roots=excluded_roots,
    )
    issues.extend(source_health.issues)
    warnings.extend(source_health.warnings)
    has_tasks = False
    for robot_file in robot_files:
        try:
            text = robot_file.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
        has_tasks = has_tasks or "*** Tasks ***" in text
    if not has_tasks and not any(
        finding["code"] == "invalid_source_utf8" and finding["path"].endswith(".robot")
        for finding in source_health.findings
    ):
        issues.append("missing_tasks_section")
    _, variable_issues = _load_and_validate_variables(root, variables)
    issues.extend(variable_issues)
    diagnostics: dict[str, object] = {
        "source_health": {
            "scanned_file_count": len(source_health.files),
            "findings": list(source_health.findings),
        }
    }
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
        command.extend(_selection_arguments(selection))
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
                "warnings": warnings,
                "path": str(path.resolve()),
                "robot_files": [str(item.resolve()) for item in robot_files],
                "source_author": "agent",
                "selection": selection,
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
        "warnings": warnings,
        "path": str(path.resolve()),
        "robot_files": [str(item.resolve()) for item in robot_files],
        "source_author": "agent",
        "selection": selection,
        "diagnostics": diagnostics,
    }

def run_robot(
    path: Path,
    *,
    variables: Path | None = None,
    output_dir: Path = Path("out"),
    output_root: Path | None = None,
    task: str | None = None,
    include_tags: Sequence[str] | None = None,
    exclude_tags: Sequence[str] | None = None,
) -> dict:
    validation = validate_robot(
        path,
        variables=variables,
        output_dir=output_dir,
        output_root=output_root,
        task=task,
        include_tags=include_tags,
        exclude_tags=exclude_tags,
    )
    if not validation["ok"]:
        return {
            "ok": False,
            "error": "validation_failed",
            "selection": validation.get("selection"),
            "warnings": validation.get("warnings", []),
            "validation": validation,
        }
    selection = validation["selection"]
    output_base, allowed_output_root, _ = _resolve_output_scope(output_dir, output_root)
    started_at = datetime.now(timezone.utc)
    started_at_text = started_at.isoformat(timespec="milliseconds").replace("+00:00", "Z")
    run_id = f"rpa-{uuid.uuid4()}"
    output_dir = _rpa_run_output_dir(output_base, run_id, started_at)
    output_dir.mkdir(parents=True, exist_ok=True)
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
    command.extend(_selection_arguments(selection))
    command.append(str(path.resolve()))
    environment = os.environ.copy()
    environment["ADH_RPA_RUN_ID"] = run_id
    environment["ADH_RPA_EVENT_PATH"] = str(event_path)
    environment["ADH_RPA_OUTPUT_DIR"] = str(output_dir)
    try:
        identity = resolve_endpoint().identity
        environment["ADH_RPA_ADH_VERSION"] = identity.adh_version
        environment["ADH_RPA_RUNTIME_ID"] = identity.runtime_id
    except (OSError, KeyError, ValueError):
        # Source-only Robot tests can run without an installed Windows runtime.
        # A real ADH action will still fail through Computer.connect().
        pass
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
    finished_at = datetime.now(timezone.utc)
    finished_at_text = finished_at.isoformat(timespec="milliseconds").replace("+00:00", "Z")
    duration_ms = max(0, int((finished_at - started_at).total_seconds() * 1000))
    events = read_events(event_path)
    completed_actions = sum(event_kind(event) == "action.end" for event in events)
    failed_actions = sum(event_kind(event) == "action.error" for event in events)
    summary_event = next(
        (event for event in reversed(events) if event_kind(event) == "robot.run.summary"),
        None,
    )
    summary_payload = (
        dict(summary_event.get("payload") or {}) if isinstance(summary_event, dict) else {}
    )
    completed_action_count = int(summary_payload.get("completed_action_count", completed_actions))
    has_side_effects = bool(summary_payload.get("has_side_effects", completed_action_count > 0))
    partial_effects = bool(
        summary_payload.get(
            "partial_effects", completed.returncode != 0 and completed_action_count > 0
        )
    )
    cleanup = summary_payload.get("cleanup", [])
    diagnostics = diagnostics_for_rpa(output_dir, run_id)
    diagnostic_ref = {
        key: diagnostics[key]
        for key in ("execution_id", "failure_event_id", "log_ref")
        if key in diagnostics
    }
    failure_artifacts = [
        str(item["path"])
        for item in diagnostics.get("artifacts", [])
        if isinstance(item, dict) and item.get("path")
    ]
    returned_diagnostics = (
        diagnostics if completed.returncode != 0 or partial_effects else diagnostic_ref
    )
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
                "selection": selection,
                "validation_warnings": validation.get("warnings", []),
                "output_root": str(allowed_output_root),
                "output_base": str(output_base),
                "output_dir": str(output_dir),
                "started_at": started_at_text,
                "finished_at": finished_at_text,
                "duration_ms": duration_ms,
                "completed_action_count": completed_action_count,
                "has_side_effects": has_side_effects,
                "partial_effects": partial_effects,
                "diagnostics": returned_diagnostics,
                "cleanup": cleanup,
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
            "final-screenshot.png",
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
        "selection": selection,
        "warnings": validation.get("warnings", []),
        "output_dir": str(output_dir),
        "output_base": str(output_base),
        "output_root": str(allowed_output_root),
        "started_at": started_at_text,
        "finished_at": finished_at_text,
        "duration_ms": duration_ms,
        "artifacts": artifacts,
        "completed_action_count": completed_action_count,
        "has_side_effects": has_side_effects,
        "partial_effects": partial_effects,
        "failure_artifacts": failure_artifacts,
        "cleanup": cleanup,
        "diagnostics": returned_diagnostics,
        "stdout": completed.stdout,
        "stderr": completed.stderr,
    }
