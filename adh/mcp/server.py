from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import Any, TextIO

from adh.execution_diagnostics import diagnostics_for_cell, read_event_page
from adh.python_runtime import PythonExecutionService
from adh.rpa import init_rpa_workspace, run_robot, validate_robot
from adh.sdk.errors import ADHError, SESSION_NOT_FOUND

from .image_content import image_content_for_result


TOOL_NAMES = (
    "start_session",
    "run_python",
    "reset_python",
    "close_session",
    "init_rpa",
    "validate_rpa",
    "run_rpa",
    "read_log_events",
)


def _schema(properties: dict[str, Any], required: list[str] | None = None) -> dict[str, Any]:
    value: dict[str, Any] = {"type": "object", "properties": properties, "additionalProperties": False}
    if required:
        value["required"] = required
    return value


TOOLS = (
    {
        "name": "start_session",
        "description": (
            "Explicitly start a persistent ADH desktop and trusted-Python session. "
            "This is optional for sequential workflows because run_python creates a "
            "connection-default session when session_id is omitted and none is live."
        ),
        "inputSchema": _schema({}),
    },
    {
        "name": "run_python",
        "description": (
            "Run trusted Python with prebound computer, session, and emit values. "
            "When session_id is omitted, reuse the connection-default session or create one automatically. "
            "Failures and partial effects include unchanged canonical event excerpts, ArtifactRefs, and log paths for agent-led debugging."
        ),
        "inputSchema": _schema(
            {
                "code": {"type": "string"},
                "session_id": {"type": ["string", "null"]},
                "timeout_ms": {"type": "integer", "minimum": 1, "default": 30000},
            },
            ["code"],
        ),
    },
    {"name": "reset_python", "description": "Reset the trusted worker globals for a session.", "inputSchema": _schema({"session_id": {"type": ["string", "null"]}})},
    {"name": "close_session", "description": "Close an idle ADH session.", "inputSchema": _schema({"session_id": {"type": ["string", "null"]}})},
    {
        "name": "init_rpa",
        "description": (
            "Create the same neutral agent-authored RPA workspace scaffold as `adh rpa init`. "
            "The destination must be absent or empty; existing agent source is never overwritten, "
            "and no business steps are generated."
        ),
        "inputSchema": _schema(
            {
                "out": {"type": "string", "minLength": 1},
                "name": {
                    "type": "string",
                    "minLength": 1,
                    "pattern": "^[A-Za-z0-9][A-Za-z0-9_.-]*$",
                },
            },
            ["out", "name"],
        ),
    },
    {
        "name": "validate_rpa",
        "description": (
            "Validate agent-authored Robot Framework RPA source without rewriting it. "
            "Optionally validates the selected task, include/exclude tags, run variables, "
            "and authorized output scope. "
            "Returns stable validation issues and the resolved Robot source files."
        ),
        "inputSchema": _schema(
            {
                "path": {"type": "string", "minLength": 1},
                "variables": {"type": ["string", "null"]},
                "output_dir": {
                    "type": ["string", "null"],
                    "description": "Root for UTC-partitioned per-run output directories.",
                },
                "output_root": {"type": ["string", "null"]},
                "task": {"type": ["string", "null"], "minLength": 1},
                "include_tags": {
                    "type": ["array", "null"],
                    "items": {"type": "string", "minLength": 1},
                },
                "exclude_tags": {
                    "type": ["array", "null"],
                    "items": {"type": "string", "minLength": 1},
                },
            },
            ["path"],
        ),
    },
    {
        "name": "run_rpa",
        "description": (
            "Run validated agent-authored Robot Framework RPA source with ADH's fixed runtime. "
            "Optionally selects one task and include/exclude tag expressions. Returns the run "
            "status, effective selection, Robot reports, ADH event log, and final screenshot when produced. "
            "Failures include unchanged canonical event excerpts, ArtifactRefs, and the per-run log path for agent-led debugging."
        ),
        "inputSchema": _schema(
            {
                "path": {"type": "string", "minLength": 1},
                "variables": {"type": ["string", "null"]},
                "output_dir": {
                    "type": ["string", "null"],
                    "description": "Root for UTC-partitioned per-run output directories.",
                },
                "output_root": {"type": ["string", "null"]},
                "task": {"type": ["string", "null"], "minLength": 1},
                "include_tags": {
                    "type": ["array", "null"],
                    "items": {"type": "string", "minLength": 1},
                },
                "exclude_tags": {
                    "type": ["array", "null"],
                    "items": {"type": "string", "minLength": 1},
                },
            },
            ["path"],
        ),
    },
    {
        "name": "read_log_events",
        "description": (
            "Read a bounded page of unchanged canonical JSONL events for agent-led debugging. "
            "Filter by execution, event, or parent event identity; use previous_cursor to page "
            "toward older matching events. This tool does not summarize or infer a cause."
        ),
        "inputSchema": _schema(
            {
                "path": {"type": "string", "minLength": 1},
                "execution_id": {"type": ["string", "null"], "minLength": 1},
                "event_id": {"type": ["string", "null"], "minLength": 1},
                "parent_event_id": {"type": ["string", "null"], "minLength": 1},
                "cursor": {"type": ["integer", "null"], "minimum": 0},
                "limit": {"type": "integer", "minimum": 1, "maximum": 50, "default": 20},
            },
            ["path"],
        ),
    },
)


class MCPExecutionServer:
    def __init__(self, service: PythonExecutionService | None = None):
        self.service = service or PythonExecutionService()
        self.default_session_id: str | None = None

    def handle(self, request: dict[str, Any]) -> dict[str, Any] | None:
        request_id = request.get("id")
        method = request.get("method")
        if request_id is None:
            return None
        try:
            if method == "initialize":
                result = {
                    "protocolVersion": "2025-06-18",
                    "capabilities": {"tools": {"listChanged": False}},
                    "serverInfo": {"name": "adh", "version": "0.1.10"},
                    "instructions": (
                        "start_session is optional: run_python without session_id reuses the connection-default "
                        "session and creates one automatically when none is live. Use an explicit start_session "
                        "and session_id only when isolation or parallel sessions are needed. Emit only compact "
                        "task-relevant values, and close_session when finished. "
                        "run_python returns compact JSON as text content and may append one screenshot as image content. "
                        "Use init_rpa, validate_rpa, and run_rpa for reusable agent-authored Robot Framework workflows. "
                        "Use read_log_events to page unchanged canonical events only when bounded diagnostics are insufficient."
                    ),
                }
            elif method == "ping":
                result = {}
            elif method == "tools/list":
                result = {"tools": list(TOOLS)}
            elif method == "tools/call":
                params = request.get("params") or {}
                result = self.call_tool(str(params.get("name", "")), params.get("arguments") or {})
            else:
                return self._error(request_id, -32601, f"Method not found: {method}")
            return {"jsonrpc": "2.0", "id": request_id, "result": result}
        except ADHError as exc:
            return self._error(request_id, -32000, exc.info.message, exc.info.model_dump())
        except (KeyError, TypeError, ValueError, OSError) as exc:
            return self._error(request_id, -32602, str(exc))

    def call_tool(self, name: str, arguments: dict[str, Any]) -> dict[str, Any]:
        if name not in TOOL_NAMES:
            raise ValueError(f"unknown tool: {name}")
        if name == "start_session":
            structured = self.service.start_session(entry_adapter="mcp")
            self.default_session_id = str(structured["session_id"])
        elif name == "run_python":
            structured = self._run_python(arguments)
        elif name == "reset_python":
            session_id = arguments.get("session_id") or self._default_session()
            structured = self.service.reset_python(session_id)
        elif name == "close_session":
            session_id = arguments.get("session_id") or self._default_session()
            structured = self.service.close_session(session_id)
            if session_id == self.default_session_id:
                self.default_session_id = None
        elif name == "init_rpa":
            structured = init_rpa_workspace(
                Path(str(arguments["out"])),
                str(arguments["name"]),
            )
        elif name == "validate_rpa":
            variables = arguments.get("variables")
            output_dir = arguments.get("output_dir")
            output_root = arguments.get("output_root")
            structured = validate_robot(
                Path(str(arguments["path"])),
                variables=None if variables is None else Path(str(variables)),
                output_dir=None if output_dir is None else Path(str(output_dir)),
                output_root=None if output_root is None else Path(str(output_root)),
                task=arguments.get("task"),
                include_tags=arguments.get("include_tags"),
                exclude_tags=arguments.get("exclude_tags"),
            )
        elif name == "run_rpa":
            variables = arguments.get("variables")
            output_dir = arguments.get("output_dir")
            output_root = arguments.get("output_root")
            structured = run_robot(
                Path(str(arguments["path"])),
                variables=None if variables is None else Path(str(variables)),
                output_dir=Path("out") if output_dir is None else Path(str(output_dir)),
                output_root=None if output_root is None else Path(str(output_root)),
                task=arguments.get("task"),
                include_tags=arguments.get("include_tags"),
                exclude_tags=arguments.get("exclude_tags"),
            )
        else:
            structured = read_event_page(
                Path(str(arguments["path"])),
                execution_id=arguments.get("execution_id"),
                event_id=arguments.get("event_id"),
                parent_event_id=arguments.get("parent_event_id"),
                cursor=arguments.get("cursor"),
                limit=int(arguments.get("limit", 20)),
            )
        status = structured.get("status")
        if name == "run_python" and (
            status != "ok" or bool(structured.get("partial_effects", False))
        ):
            structured = dict(structured)
            structured["diagnostics"] = diagnostics_for_cell(structured)
        image: dict[str, Any] | None = None
        fallback: str | None = None
        if name == "run_python":
            image, fallback = image_content_for_result(structured)
        elif name == "run_rpa":
            image, fallback = _rpa_image_content_for_result(structured)
        inlined_artifact_id = None
        if image is not None:
            metadata = image.get("_meta")
            if isinstance(metadata, dict):
                value = metadata.get("adh/artifactId")
                if isinstance(value, str):
                    inlined_artifact_id = value
        content: list[dict[str, Any]] = [{
            "type": "text",
            "text": _text_content(name, structured, inlined_artifact_id=inlined_artifact_id),
        }]
        if image is not None:
            content.append(image)
        elif fallback is not None:
            content.append({"type": "text", "text": fallback})
        return {
            "content": content,
            "isError": bool(
                (name == "run_python" and status != "ok")
                or (
                    name in {"init_rpa", "validate_rpa", "run_rpa", "read_log_events"}
                    and structured.get("ok") is not True
                )
            ),
        }

    def _run_python(self, arguments: dict[str, Any]) -> dict[str, Any]:
        explicit_session_id = arguments.get("session_id")
        session_id = str(explicit_session_id) if explicit_session_id else self._default_session()
        call = {
            "code": str(arguments["code"]),
            "session_id": session_id,
            "timeout_ms": int(arguments.get("timeout_ms", 30_000)),
            "entry_adapter": "mcp",
        }
        try:
            return self.service.run_python(**call)
        except ADHError as exc:
            if explicit_session_id or exc.info.code != SESSION_NOT_FOUND:
                raise
            # The connection-default session may have been closed outside this
            # MCP server. Recreate it once; explicit session ids never silently
            # switch to a different session.
            self.default_session_id = None
            call["session_id"] = self._default_session()
            return self.service.run_python(**call)

    def _default_session(self) -> str:
        if self.default_session_id is None:
            value = self.service.start_session(entry_adapter="mcp")
            self.default_session_id = str(value["session_id"])
        return self.default_session_id

    @staticmethod
    def _error(request_id: Any, code: int, message: str, data: Any = None) -> dict[str, Any]:
        error: dict[str, Any] = {"code": code, "message": message}
        if data is not None:
            error["data"] = data
        return {"jsonrpc": "2.0", "id": request_id, "error": error}

    def close(self) -> None:
        if self.default_session_id is not None:
            try:
                self.service.close_session(self.default_session_id)
            except (ADHError, OSError):
                pass
            self.default_session_id = None


def _text_content(
    name: str,
    structured: dict[str, Any],
    *,
    inlined_artifact_id: str | None = None,
) -> str:
    payload = _content_payload(name, structured, inlined_artifact_id=inlined_artifact_id)
    return json.dumps(payload, ensure_ascii=False, separators=(",", ":"))


def _content_payload(
    name: str,
    structured: dict[str, Any],
    *,
    inlined_artifact_id: str | None = None,
) -> dict[str, Any]:
    status = structured.get("status")
    if name == "start_session":
        return _selected(structured, "status", "session_id", "worker_generation")
    if name == "reset_python":
        return _selected(structured, "status", "session_id", "worker_generation")
    if name == "close_session":
        return _selected(structured, "status", "session_id")
    if name == "init_rpa":
        return _selected(
            structured,
            "ok",
            "error",
            "out",
            "name",
            "created",
            "business_steps_generated",
        )
    if name == "validate_rpa":
        return _selected(
            structured,
            "ok",
            "error",
            "issues",
            "warnings",
            "path",
            "robot_files",
            "source_author",
            "selection",
            "diagnostics",
        )
    if name == "run_rpa":
        return _selected(
            structured,
            "ok",
            "status",
            "exit_code",
            "error",
            "validation",
            "run_id",
            "path",
            "selection",
            "warnings",
            "output_dir",
            "output_base",
            "output_root",
            "started_at",
            "finished_at",
            "duration_ms",
            "artifacts",
            "completed_action_count",
            "has_side_effects",
            "partial_effects",
            "failure_artifacts",
            "cleanup",
            "diagnostics",
            "stdout",
            "stderr",
        )
    if name == "read_log_events":
        return _selected(
            structured,
            "ok",
            "path",
            "filters",
            "events",
            "page",
            "source_truncated",
        )
    if name != "run_python":
        return {"status": status or "ok"}

    completed_action_count = int(structured.get("completed_action_count", 0))
    payload: dict[str, Any] = {
        "status": status or "ok",
        "emitted": structured.get("emitted", []),
    }
    if completed_action_count:
        payload["completed_action_count"] = completed_action_count
    if bool(structured.get("partial_effects", False)):
        payload["partial_effects"] = True
    for key in ("stdout", "stderr", "error"):
        value = structured.get(key)
        if value not in (None, ""):
            payload[key] = value
    diagnostics = structured.get("diagnostics")
    if isinstance(diagnostics, dict) and diagnostics:
        payload["diagnostics"] = diagnostics

    truncation: dict[str, Any] = {}
    if bool(structured.get("emitted_truncated", False)):
        truncation["emitted_dropped_count"] = int(structured.get("emitted_dropped_count", 0))
        truncation["emitted_original_bytes"] = int(structured.get("emitted_original_bytes", 0))
        truncation["emitted_limit_bytes"] = int(structured.get("emitted_limit_bytes", 0))
        preview = structured.get("emitted_preview")
        if isinstance(preview, str) and preview:
            truncation["emitted_preview"] = preview
        artifact_id = structured.get("emitted_overflow_artifact_id")
        if isinstance(artifact_id, str) and artifact_id:
            truncation["complete_output_artifact_id"] = artifact_id
        artifact_error = structured.get("emitted_overflow_artifact_error")
        if isinstance(artifact_error, str) and artifact_error:
            truncation["complete_output_artifact_error"] = artifact_error
    duplicate_count = int(structured.get("emitted_duplicate_count", 0))
    if duplicate_count:
        truncation["emitted_duplicate_count"] = duplicate_count
    if bool(structured.get("stdout_truncated", False)):
        truncation["stdout"] = True
    if bool(structured.get("stderr_truncated", False)):
        truncation["stderr"] = True
    if truncation:
        payload["truncation"] = truncation

    artifacts = _unreferenced_artifacts(
        structured.get("artifacts"),
        structured.get("emitted"),
        inlined_artifact_id=inlined_artifact_id,
    )
    if artifacts:
        payload["artifacts"] = artifacts
    return payload


def _rpa_image_content_for_result(
    structured: dict[str, Any],
) -> tuple[dict[str, Any] | None, str | None]:
    artifacts = structured.get("artifacts")
    if not isinstance(artifacts, dict):
        return None, None
    screenshot = artifacts.get("final-screenshot.png")
    media_type = "image/png"
    if not isinstance(screenshot, str) or not screenshot:
        screenshot = artifacts.get("final-screenshot.bmp")
        media_type = "image/bmp"
    if not isinstance(screenshot, str) or not screenshot:
        return None, None
    run_id = str(structured.get("run_id") or "rpa")
    return image_content_for_result({
        "artifacts": [{
            "id": f"{run_id}:final-screenshot",
            "kind": "image",
            "media_type": media_type,
            "path": screenshot,
            "redacted": False,
        }],
        "emitted": [],
    })


def _selected(value: dict[str, Any], *keys: str) -> dict[str, Any]:
    return {key: value[key] for key in keys if value.get(key) is not None}


def _unreferenced_artifacts(
    artifacts: Any,
    emitted: Any,
    *,
    inlined_artifact_id: str | None,
) -> list[dict[str, Any]]:
    if not isinstance(artifacts, list):
        return []
    referenced = _artifact_ids(emitted)
    if inlined_artifact_id is not None:
        referenced.add(inlined_artifact_id)
    return [
        artifact
        for artifact in artifacts
        if isinstance(artifact, dict)
        and (not isinstance(artifact.get("id"), str) or artifact.get("id") not in referenced)
    ]


def _artifact_ids(value: Any) -> set[str]:
    found: set[str] = set()
    if isinstance(value, dict):
        artifact_id = value.get("id")
        if value.get("kind") in {"image", "tree", "jsonl", "text", "file"} and isinstance(artifact_id, str):
            found.add(artifact_id)
        for item in value.values():
            found.update(_artifact_ids(item))
    elif isinstance(value, list):
        for item in value:
            found.update(_artifact_ids(item))
    return found


def serve_stdio(reader: TextIO | None = None, writer: TextIO | None = None) -> int:
    if reader is None:
        _reconfigure_utf8(sys.stdin)
        reader = sys.stdin
    if writer is None:
        _reconfigure_utf8(sys.stdout)
        writer = sys.stdout
    server = MCPExecutionServer()
    try:
        for line in reader:
            if not line.strip():
                continue
            try:
                request = json.loads(line)
                if not isinstance(request, dict):
                    raise TypeError("JSON-RPC request must be an object")
                response = server.handle(request)
            except (json.JSONDecodeError, TypeError) as exc:
                response = MCPExecutionServer._error(None, -32700, str(exc))
            if response is not None:
                writer.write(json.dumps(response, ensure_ascii=False, separators=(",", ":")) + "\n")
                writer.flush()
    finally:
        server.close()
    return 0


def _reconfigure_utf8(stream: TextIO) -> None:
    reconfigure = getattr(stream, "reconfigure", None)
    if reconfigure is None:
        return
    try:
        reconfigure(encoding="utf-8")
    except (OSError, ValueError):
        # Custom hosts may provide a stream that cannot be reconfigured. In
        # those hosts the caller remains responsible for supplying UTF-8 I/O.
        pass


__all__ = ["MCPExecutionServer", "TOOLS", "TOOL_NAMES", "serve_stdio"]
