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
