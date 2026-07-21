from __future__ import annotations

from adh.mcp.server import MCPExecutionServer, TOOL_NAMES
from adh.python_runtime.execution_service import PythonExecutionService

from tests.contract.windows_protocol.test_stage6_execution import service


def test_mcp_inventory_is_exactly_four_tools() -> None:
    server = MCPExecutionServer(service())
    response = server.handle({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}})
    assert response is not None
    assert tuple(tool["name"] for tool in response["result"]["tools"]) == TOOL_NAMES


def test_cli_and_mcp_service_paths_have_canonical_parity() -> None:
    current: PythonExecutionService = service()
    cli_session = current.start_session(entry_adapter="cli")
    cli = current.run_python(code="emit({'value': 42})\n6 * 7", session_id=cli_session["session_id"], entry_adapter="cli")
    mcp_server = MCPExecutionServer(current)
    call = mcp_server.call_tool("run_python", {"code": "emit({'value': 42})\n6 * 7"})
    mcp = call["structuredContent"]
    for field in ("adh_version", "runtime_id", "status", "emitted", "stdout", "stderr", "error"):
        assert cli[field] == mcp[field]
    assert cli["entry_adapter"] == "cli"
    assert mcp["entry_adapter"] == "mcp"
