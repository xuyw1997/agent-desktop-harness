from __future__ import annotations

import json
import sys
from typing import Any, TextIO

from adh.python_runtime import PythonExecutionService
from adh.sdk.errors import ADHError, SESSION_NOT_FOUND

from .image_content import image_content_for_result


TOOL_NAMES = ("start_session", "run_python", "reset_python", "close_session")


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
            "When session_id is omitted, reuse the connection-default session or create one automatically."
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
                    "serverInfo": {"name": "adh", "version": "0.1.0"},
                    "instructions": (
                        "start_session is optional: run_python without session_id reuses the connection-default "
                        "session and creates one automatically when none is live. Use an explicit start_session "
                        "and session_id only when isolation or parallel sessions are needed. Emit only compact "
                        "task-relevant values, and close_session when finished. "
                        "run_python returns compact JSON as text content and may append one screenshot as image content."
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
        else:
            session_id = arguments.get("session_id") or self._default_session()
            structured = self.service.close_session(session_id)
            if session_id == self.default_session_id:
                self.default_session_id = None
        status = structured.get("status")
        image: dict[str, Any] | None = None
        fallback: str | None = None
        if name == "run_python":
            image, fallback = image_content_for_result(structured)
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
            "isError": bool(name == "run_python" and status != "ok"),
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

    truncation: dict[str, Any] = {}
    if bool(structured.get("emitted_truncated", False)):
        truncation["emitted_dropped_count"] = int(structured.get("emitted_dropped_count", 0))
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
