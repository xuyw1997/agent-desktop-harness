# ADH development practice

Use the repository's Windows wrappers rather than reconstructing build and
runtime commands:

```powershell
scripts\dev\windows\refresh.cmd -SkipRuntime
scripts\dev\windows\mcp.cmd
scripts\dev\windows\cli.cmd
scripts\dev\windows\check.cmd
scripts\dev\windows\benchmark.cmd
scripts\dev\windows\status.cmd
scripts\dev\windows\stop.cmd
```

`mcp.cmd` runs the current checkout's Python adapter against the installed
development daemon and driver. `cli.cmd` opens the trusted Python REPL; leave it
with `:quit`. Use `check.cmd -WithSmoke` only when interactive desktop smoke
coverage is required.

`refresh.cmd` also registers `%LOCALAPPDATA%\ADH Dev\adh.exe mcp` in the current
user's Codex configuration and runs the exact four-tool inventory probe. Restart
Codex after refresh before checking for newly loaded MCP tools.

`benchmark.cmd` exercises 12 independent native CLI processes against the
daemon-owned persistent worker. It enforces the Stage 8 P50/workflow gates and
writes machine-readable evidence to
`.adh-dev\logs\stage8-cli-benchmark.json`.

Keep Cargo output under `native\windows\target` and do not run `cargo clean` in
the normal loop. Stable paths preserve incremental fingerprints and endpoint
security approvals.

Use `adh python --code`, `adh python --file`, or a checked-in smoke script for
diagnostic automation. These noninteractive commands take the native CLI fast
path and reuse the current daemon session; add `--ephemeral` when reuse is not
wanted.
Do not add a second set of single-action CLI commands or a custom native protocol
client.
