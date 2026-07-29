# ADH Smoke Registry

`cases.yaml` is the canonical smoke inventory. It intentionally uses the JSON-compatible YAML 1.2 subset so the bootstrap CLI can validate it with the Python standard library before the locked runtime dependencies are installed.

The current short-term inventory contains nine S0/S1 cases. Each case points to a concrete Python script and a registered fixture/cleanup strategy. The runner supplies fixture environment variables and chooses an executor:

- `python_cell`: execute the script as one trusted ADH Python cell with prebound `computer`, `session`, and `emit`.
- `runner_probe`: collect host/runtime evidence, expose it through environment variables, then execute the assertion script. For `S0-01` it must independently probe CLI, daemon, driver, worker and runtime manifest and provide `ADH_SMOKE_COMPONENT_IDENTITIES` as a JSON object; copying one manifest value into five labels is not valid evidence.
- `adapter_parity`: execute the same successful action source through CLI and MCP, set `ADH_SMOKE_CLI_RESULT` and `ADH_SMOKE_MCP_RESULT`, then run the comparison script. It must also provide `child_events_resolved=true` only after resolving every returned child event id in that run's canonical event log. Canonical result fields compare exactly; runtime-generated session/cell IDs, timing and artifact IDs compare by documented shape, while `entry_adapter` must differ as `cli` versus `mcp`.

Commands available now:

```text
scripts/windows/smoke.cmd list --platform windows
scripts/windows/smoke.cmd validate
scripts/windows/smoke.cmd docs --check
scripts/windows/smoke.cmd run S1-03 --platform windows
scripts/windows/smoke.cmd run --tier S1 --platform windows
```

`scripts/windows/smoke.cmd run` executes every registry case through the shared Execution Service using the bundled product runtime. The Windows runner owns real-app fixture startup, exact-window selection, timeout, cleanup, canonical result collection, and CLI/MCP parity validation; it never falls back to the legacy hard-coded macOS cases.
