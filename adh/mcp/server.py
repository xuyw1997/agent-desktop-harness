from __future__ import annotations

import json
import sys
from typing import Any, TextIO

from adh.python_runtime import PythonExecutionService
from adh.sdk.errors import ADHError

from .image_content import image_content_for_result


TOOL_NAMES = ("start_session", "run_python", "reset_python", "close_session")


def _schema(properties: dict[str, Any], required: list[str] | None = None) -> dict[str, Any]:
    value: dict[str, Any] = {"type": "object", "properties": properties, "additionalProperties": False}
    if required:
        value["required"] = required
    return value


TOOLS = (
    {"name": "start_session", "description": "Start a persistent ADH desktop and trusted-Python session.", "inputSchema": _schema({})},
    {
        "name": "run_python",
        "description": "Run trusted Python with prebound computer, session, and emit values.",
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
                        "Call start_session once, reuse its session_id for related run_python cells, "
                        "emit only compact task-relevant values, and close_session when finished. "
                        "run_python may return one screenshot as image content alongside structured results."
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
            session_id = arguments.get("session_id") or self._default_session()
            structured = self.service.run_python(
                code=str(arguments["code"]),
                session_id=session_id,
                timeout_ms=int(arguments.get("timeout_ms", 30_000)),
                entry_adapter="mcp",
            )
        elif name == "reset_python":
            session_id = arguments.get("session_id") or self._default_session()
            structured = self.service.reset_python(session_id)
        else:
            session_id = arguments.get("session_id") or self._default_session()
            structured = self.service.close_session(session_id)
            if session_id == self.default_session_id:
                self.default_session_id = None
        status = structured.get("status")
        summary = (
            f"{structured.get('completed_action_count', 0)} actions completed"
            if name == "run_python" and status == "ok"
            else f"{name}: {status or 'ok'}"
        )
        content: list[dict[str, Any]] = [{"type": "text", "text": summary}]
        if name == "run_python":
            image, fallback = image_content_for_result(structured)
            if image is not None:
                content.append(image)
            elif fallback is not None:
                content.append({"type": "text", "text": fallback})
        return {
            "content": content,
            "structuredContent": structured,
            "isError": bool(name == "run_python" and status != "ok"),
        }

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
