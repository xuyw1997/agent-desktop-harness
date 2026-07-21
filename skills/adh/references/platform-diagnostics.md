# Windows platform diagnostics

## Readiness

Run `adh dev doctor --json` before automation. Require matching ADH/runtime
identities and `ready=true`. Follow `next_action` exactly when readiness fails.

Useful lifecycle commands are:

```powershell
adh dev start-daemon
adh dev stop-daemon
adh dev windows restart-driver
adh dev windows repair-pipe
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

## Distributed skill location

The canonical Windows payload contains this skill at `skills\adh`. A user
installation copies it to `%LOCALAPPDATA%\ADH Dev\skills\adh`. The npm package
contains the same canonical payload under `dist\windows\x64\skills\adh`.
