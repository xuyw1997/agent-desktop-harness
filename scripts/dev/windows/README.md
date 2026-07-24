# Windows native dev lifecycle

## One-command workflow

Run these commands from the repository root. Every `.cmd` wrapper launches
PowerShell with `-ExecutionPolicy Bypass`, so the machine-wide PowerShell policy
does not need to be changed.

```powershell
# Rebuild, reinstall, and verify the local development payload.
scripts\dev\windows\refresh.cmd

# Start the MCP stdio server from the current repository source.
scripts\dev\windows\mcp.cmd

# Enter the repository's interactive trusted-Python CLI.
scripts\dev\windows\cli.cmd

# Run the Windows Python contract tests.
scripts\dev\windows\check.cmd

# Measure the native persistent-session CLI and save Stage 8 evidence.
scripts\dev\windows\benchmark.cmd

# Inspect the installed development payload and daemon/driver.
scripts\dev\windows\status.cmd

# Stop the development daemon and driver.
scripts\dev\windows\stop.cmd
```

`refresh.cmd` is the normal edit-build-install loop. It stops the existing
development service, stages the embedded Python runtime from the local cache,
builds the Rust workspace, installs to `%LOCALAPPDATA%\ADH Dev`, and runs basic
probes. On a machine whose runtime cache has not been populated yet, run
`refresh.cmd -Online` once. Use `refresh.cmd -SkipRuntime` when only native Rust
code changed and the staged runtime is already current.

By default, `refresh.cmd` prints only five short progress lines and writes the
underlying command output to `.adh-dev\logs\refresh.log`. If a step fails, the
last 40 log lines are shown automatically. Run `refresh.cmd -Verbose` to stream
the complete build, install, and probe output to the console.

`mcp.cmd` is intended to be configured directly as an MCP client's stdio
command; it does not require Codex registration. The client starts the command
and communicates over stdin/stdout, so a quiet, apparently waiting process is
normal. It uses live Python source from this checkout while the daemon/driver
come from the installed development payload. To exercise the fully installed
MCP entry point instead, use `mcp.cmd -InstalledMcp`.

`refresh.cmd` runs `adh install agent --client codex --scope user`, which
atomically refreshes `~/.agents/skills/adh`, registers the installed
`%LOCALAPPDATA%\ADH Dev\adh.exe mcp` entry in the current user's
`~/.codex/config.toml`, and probes that its inventory contains exactly
`start_session`, `run_python`, `reset_python`, and `close_session`. Restart Codex
after refresh, then use `/mcp` or run
`adh mcp status --client codex --scope user` to verify the installation. For a
trusted repository-local registration, use `adh install mcp --client codex
--scope project` instead.

When CLI-only integration needs a screenshot or tree file outside the ADH data
root, use `adh artifact get <artifact-id>` or `adh artifact export <artifact-id>
--output <path>`. Artifact ids are opaque; do not copy or guess internal paths.

`cli.cmd` starts the daemon if necessary and opens `adh python` from the current
checkout. Exit the REPL with `:quit` (or Ctrl+Z followed by Enter). Add the native
S0/S1 smoke suite to the contract checks with `check.cmd -WithSmoke`.

Noninteractive `adh python --code` and `--file` use the Rust CLI fast path and
reuse one daemon-owned current session across separate shell processes. Use
`adh python session current|start|list|use|reset|close` to manage it,
`--session <id>` for explicitly isolated parallel tasks, and `--ephemeral` for
a one-shot worker. `benchmark.cmd` runs the 12-process performance gate and
writes `.adh-dev\logs\stage8-cli-benchmark.json`.

All wrappers set `ADH_DATA_ROOT` to the repository-local `.adh-dev` directory.
Cargo output remains in the fixed `native\windows\target` tree. Do not run
`cargo clean` during the normal loop: retaining this tree keeps dependency
fingerprints and executable paths stable for endpoint-security approvals.

The native payload uses one fixed Cargo output root and the locked MSVC target:

```text
native\windows\target\x86_64-pc-windows-msvc\debug
```

Build and install:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\dev\windows\build.ps1
powershell -ExecutionPolicy Bypass -File scripts\dev\windows\install.ps1
```

The installer stages the native payload at `%LOCALAPPDATA%\ADH Dev`, keeps all
writable state under `%ADH_DATA_ROOT%` or `%LOCALAPPDATA%\ADH`, and refuses to
replace the payload while the daemon or driver is still running. It also adds
`%LOCALAPPDATA%\ADH Dev` to the current user's `PATH` idempotently. Open a new
PowerShell window after the first install so that `adh` resolves as a command.
The packaged ADH agent skill is refreshed at `%USERPROFILE%\.agents\skills\adh`;
other user skills under `.agents\skills` are left unchanged.

Lifecycle commands are native and do not require Python:

```powershell
adh dev doctor --json
adh dev status --json
adh dev stop-daemon
adh dev start-daemon
adh dev windows driver-status --json
adh dev windows restart-driver
adh dev windows repair-pipe
```

`adh-dev.cmd` is a development shim for validating that PATH/cwd-based launchers
still enter the real installed `adh.exe`; sibling discovery remains based on
the final executable path.
