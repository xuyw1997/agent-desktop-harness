# ADH Smoke Registry

`cases.yaml` is the canonical smoke inventory. It intentionally uses the JSON-compatible YAML 1.2 subset so the bootstrap CLI can validate it with the Python standard library before the locked runtime dependencies are installed.

The current short-term inventory contains nine S0/S1 cases. Each case points to a concrete Python script and a registered fixture/cleanup strategy. The runner supplies fixture environment variables and chooses an executor:

- `python_cell`: execute the script as one trusted ADH Python cell with prebound `computer`, `session`, and `emit`.
- `runner_probe`: collect host/runtime evidence, expose it through environment variables, then execute the assertion script. For `S0-01` it must independently probe CLI, daemon, driver, worker and runtime manifest and provide `ADH_SMOKE_COMPONENT_IDENTITIES` as a JSON object; copying one manifest value into five labels is not valid evidence.
- `adapter_parity`: execute the same successful action source through CLI and MCP, set `ADH_SMOKE_CLI_RESULT` and `ADH_SMOKE_MCP_RESULT`, then run the comparison script. It must also provide `child_events_resolved=true` only after resolving every returned child event id in that run's canonical event log. Canonical result fields compare exactly; runtime-generated session/cell IDs, timing and artifact IDs compare by documented shape, while `entry_adapter` must differ as `cli` versus `mcp`.

Commands available now:

```text
adh dev smoke list --platform windows
adh dev smoke validate
adh dev smoke docs --check
```

`adh dev smoke run <id>` resolves the canonical case today, but returns `python_execution_service_not_implemented` until the shared Execution Service and fixture runner land. This prevents the old hard-coded macOS runner from accidentally executing a different case that reused the same ID.
