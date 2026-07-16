# Windows native dev lifecycle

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
replace the payload while the daemon or driver is still running.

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
