# Windows platform diagnostics

## Readiness

When the seven host-managed MCP tools are loaded, use `run_python` as the normal
readiness boundary and do not probe ADH through the shell first. Use the
following CLI diagnostics when MCP tools are absent, an MCP call fails before a
cell starts, or a CLI-only host needs readiness evidence. Require matching
ADH/runtime identities and `ready=true`; follow `next_action` exactly on failure.

```powershell
adh doctor --json
```

Useful lifecycle commands are:

```powershell
adh start
adh stop
adh windows restart-driver
adh windows repair-pipe
```

Do not use macOS permission commands such as `adh grant` on Windows.

## Session and integrity

ADH controls the current interactive desktop session. The daemon, driver,
target app, and agent must have compatible user/session identity and integrity.
Windows UIPI can block a medium-integrity ADH process from controlling an
elevated target. Do not solve this by silently elevating or weakening security;
report the mismatch and ask the user to align process integrity when allowed.

Stop when the desktop is locked. Reconnect and observe after session switches,
RDP changes, daemon restarts, or driver restarts.

## Capture and coordinates

Observation screenshots use window-relative image pixels. The top-left pixel is
`(0, 0)`, and `screen.width`/`screen.height` match the artifact dimensions.
Do not transform public points using desktop origin or DPI scale.

If capture or the accessibility tree fails, inspect Doctor output and the
reported recovery. Do not substitute an unrelated screenshot or input tool,
because that would bypass ADH policy and event logging.

For Codex MCP readiness, run:

```powershell
adh mcp status --client codex --scope user
```

The status is ready only when the configured command points to the current
installed ADH identity and a real STDIO `tools/list` probe returns exactly these
seven tools: `start_session`, `run_python`, `reset_python`, `close_session`,
`init_rpa`, `validate_rpa`, and `run_rpa`. Restart Codex after installation or refresh. If MCP image transport
reports a fallback, continue from the tree and do not repeatedly read the same
internal artifact path; use `adh artifact export` only in a CLI-only host.

Codex shell commands can run under a restricted token that cannot open the ADH
user/session named pipe even though the host-managed MCP server can. In that
case `adh doctor --json` reports `sandbox_ipc_denied`, sets
`next_action=use_registered_mcp_or_run_cli_outside_sandbox`, and includes the
pipe and client identity diagnostics. This is not evidence that the daemon is
stopped. Prefer the seven loaded MCP tools; otherwise check/install MCP outside
the shell sandbox and restart Codex. Never add broad principals to the pipe DACL.
