import json
import os


cli = json.loads(os.environ["ADH_SMOKE_CLI_RESULT"])
mcp = json.loads(os.environ["ADH_SMOKE_MCP_RESULT"])
mcp_event_diagnostics = json.loads(os.environ["ADH_SMOKE_MCP_EVENT_DIAGNOSTICS"])
expected_methods = json.loads(
    os.environ.get("ADH_SMOKE_EXPECTED_ACTION_METHODS", '["click", "type_text"]')
)

for field in ("status", "completed_action_count", "emitted"):
    assert cli[field] == mcp[field], f"CellResult mismatch for {field}: {cli[field]!r} != {mcp[field]!r}"

assert cli["child_action_methods"] == expected_methods, (
    f"CLI child action methods: {cli['child_action_methods']!r}; expected {expected_methods!r}"
)

assert cli["entry_adapter"] == "cli"
assert cli["status"] == mcp["status"] == "ok"
assert "error" not in mcp
assert "partial_effects" not in mcp
assert "adh_version" not in mcp
assert "runtime_id" not in mcp
assert cli["error"] is None
assert cli["completed_action_count"] == len(expected_methods)
assert cli["has_side_effects"] is True
assert cli["partial_effects"] is False
assert cli["child_event_ids"]
assert cli["child_events_resolved"] is True
assert mcp_event_diagnostics["child_event_ids"]
assert mcp_event_diagnostics["child_action_methods"] == expected_methods, (
    "MCP child action methods: "
    f"{mcp_event_diagnostics['child_action_methods']!r}; expected {expected_methods!r}"
)
assert mcp_event_diagnostics["child_events_resolved"] is True
for field in ("session_id", "cell_id"):
    assert isinstance(cli[field], str) and cli[field]
assert isinstance(cli["worker_generation"], int) and cli["worker_generation"] >= 1
assert isinstance(cli["duration_ms"], (int, float)) and cli["duration_ms"] >= 0

def artifact_shape(result):
    return [
        {
            "kind": artifact["kind"],
            "media_type": artifact["media_type"],
            "redacted": artifact["redacted"],
            "truncated": artifact["truncated"],
        }
        for artifact in result["artifacts"]
    ]


assert artifact_shape(cli) == artifact_shape(mcp)
print(
    json.dumps(
        {
            "status": cli["status"],
            "child_action_methods": cli["child_action_methods"],
            "completed_action_count": cli["completed_action_count"],
            "artifact_shape": artifact_shape(cli),
        }
    )
)
