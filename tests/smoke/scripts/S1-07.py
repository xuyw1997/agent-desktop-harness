import json
import os


cli = json.loads(os.environ["ADH_SMOKE_CLI_RESULT"])
mcp = json.loads(os.environ["ADH_SMOKE_MCP_RESULT"])
expected_methods = json.loads(
    os.environ.get("ADH_SMOKE_EXPECTED_ACTION_METHODS", '["click", "type_text"]')
)

for field in (
    "adh_version",
    "runtime_id",
    "status",
    "completed_action_count",
    "has_side_effects",
    "partial_effects",
    "last_value",
    "emitted",
    "stdout",
    "stderr",
    "stdout_truncated",
    "stderr_truncated",
    "error",
):
    assert cli[field] == mcp[field], f"CellResult mismatch for {field}: {cli[field]!r} != {mcp[field]!r}"

assert cli["child_action_methods"] == mcp["child_action_methods"]
assert cli["child_action_methods"] == expected_methods

assert cli["entry_adapter"] == "cli"
assert mcp["entry_adapter"] == "mcp"
for result in (cli, mcp):
    assert result["status"] == "ok"
    assert result["error"] is None
    assert result["completed_action_count"] == len(expected_methods)
    assert result["has_side_effects"] is True
    assert result["partial_effects"] is False
    assert result["child_event_ids"]
    assert result["child_events_resolved"] is True
    for field in ("session_id", "cell_id"):
        assert isinstance(result[field], str) and result[field]
    assert isinstance(result["worker_generation"], int) and result["worker_generation"] >= 1
    assert isinstance(result["duration_ms"], (int, float)) and result["duration_ms"] >= 0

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
