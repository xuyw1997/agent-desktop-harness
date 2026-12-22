# Windows Stage 2 native runtime history

Stage 2 originally staged three unsigned native binaries. The current repository
build installs the verified product-shaped payload at the canonical root:

```text
%LOCALAPPDATA%\Programs\ADH\payload\adh.exe
%LOCALAPPDATA%\Programs\ADH\payload\adhd.exe
%LOCALAPPDATA%\Programs\ADH\payload\adh-windows-driver.exe
```

The daemon endpoint is scoped by both the current user SID and Windows Terminal
Session ID:

```text
\\.\pipe\adh-session-{user-sid}-{terminal-session-id}
```

The pipe DACL is protected and grants access only to the current user SID.
Console and RDP sessions for the same user therefore use different endpoints.

The Stage 2 Doctor report is intentionally not product-ready. A healthy native
daemon and driver still report:

```text
ready=false
issue=embedded_runtime_not_staged
next_action=repair_python_runtime
python_runtime.mode=unavailable
python_execution.worker_ready=false
```

All writable logs, session metadata, artifacts, and crash evidence are placed
under `ADH_DATA_ROOT` when set, otherwise `%LOCALAPPDATA%\ADH`. The install root
is treated as read-only after staging.

Debug and release builds retain PDB information in repository/release symbol
outputs rather than a second installed runtime (Rust maps the driver binary to
`adh_windows_driver.pdb`); panic evidence is written under
`<ADH_DATA_ROOT>\crash` as a text backtrace plus minidump.

## Maintenance with a running Windows daemon

Use `adh status --json` to inspect the daemon for this user and terminal session.
The original identity fields remain available. Check for `safe_shutdown` in
`capabilities` and an explicit `safe_to_stop: true` before requesting maintenance.
A missing field or a failed status request means that maintenance must wait.

- `session_count` includes sessions waiting between Python cells.
- `busy_session_count` counts sessions with a lease or active cell.
- `idle_session_count` counts the remaining open sessions. These still block maintenance.

The snapshot does not reserve the daemon. Run `adh windows stop-if-idle --json`
to acquire exclusive access and recheck open sessions and workers. The daemon
returns `session_busy` with recovery `defer_maintenance` if it cannot establish
idleness. Success requires `ok: true` after the daemon exits. A failure or
timeout requires another status check before attempting maintenance again.

Callers replacing a shared installation must check all terminal sessions for
that user before and after this command. Leave the installation alone if any
other instance might be active. Never fall back to `adh stop` or probe with
`adh stop --if-idle`. Older clients can ignore extra arguments and stop an
active daemon. The explicit `stop` command retains its existing behavior.

## Driver and worker recovery

A disconnected client does not end the driver. The daemon starts a replacement
for its exited child on the next request. Listing, lookup and observation calls
can retry one transient transport failure within a shared 15-second budget.
A user stop cancels recovery. The daemon never automatically repeats an input,
focus, launch or other action. If a reply is lost after dispatch, check
`details.action_outcome_unknown` and `recovery: observe_before_retry`. Inspect
the desktop and verify the effect before deciding whether to act again.

`adh doctor --json` retains the `worker_unavailable` issue. See
`platform_details.python_execution.worker_probe` for the reason, elapsed
milliseconds, OS error and process exit code when available. Missing components,
an invalid runtime manifest and a mismatched identity indicate a damaged or
mixed installation. Investigate launch failures and the 10-second probe timeout
before reinstalling.

Runtime health records are written to
`<ADH_DATA_ROOT>/logs/events/health-<terminal-session-id>.jsonl`. Each terminal
session retains the current file and one previous file, up to 1 MiB each.
These records omit desktop contents, request parameters, Python source, raw
worker output and user paths. Normal audit events retain their existing format.
