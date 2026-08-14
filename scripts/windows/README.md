# Windows repository workflows

These wrappers operate on the single ADH product runtime at
`%LOCALAPPDATA%\Programs\ADH\payload`. They do not create or register a second
development runtime.

```powershell
scripts\windows\refresh.cmd
scripts\windows\build.cmd
scripts\windows\check.cmd
scripts\windows\smoke.cmd validate
scripts\windows\smoke.cmd run --tier S1 --platform windows
scripts\windows\mcp.cmd
scripts\windows\repl.cmd
scripts\windows\benchmark.cmd
scripts\windows\status.cmd
scripts\windows\stop.cmd
```

`refresh.cmd` builds and statically verifies the canonical release-shaped
payload before stopping the installed runtime. It activates the payload with a
sibling staging/backup swap and restores the previous payload if start or
Doctor readiness fails. The console reports six numbered stages with elapsed
time and prints the last 40 log lines on failure; detailed build output remains
in `.adh-work\logs\refresh.log`. The build wait is bound to the direct build
host so long-lived compiler telemetry descendants cannot stall refresh. After
Doctor succeeds, it normalizes the user `PATH` to
the stable payload, removes obsolete pre-single-runtime entries, and broadcasts
the environment change. Existing shells and agent hosts must restart when the
reported `shell_restart_required` value is true. Use `-Online` when the locked
Python runtime is not yet cached. Use `-SkipBuild` only when
`dist\release\windows\x64` has already passed the release verifier. After
runtime verification, refresh runs
`adh install agent --client codex --scope user` by default so the installed
skill and host MCP configuration stay aligned with the activated payload.
The installation is content-idempotent: an unchanged installed skill is not
replaced, and an already-correct Codex MCP section does not rewrite the user's
top-level `config.toml`. The refresh result reports skill and MCP configuration
updates separately.
Existing `-RegisterAgent` invocations remain
accepted but no longer need the flag. Use `-SkipAgentRegistration` only for a
deliberate payload-only refresh that must leave the installed agent integration
unchanged.

The installed CLI execution surface matches MCP exactly:

```text
start_session / run_python / reset_python / close_session
```
