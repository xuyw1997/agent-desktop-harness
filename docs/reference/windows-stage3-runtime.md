# Windows Stage 3 observe runtime history

Stage 3 extends the user/session-scoped Windows native runtime with the direct
SDK vertical slice:

- `Computer.launch_app`
- `Computer.list_windows`
- `Computer.get_window`
- `Computer.observe`

The daemon remains the owner of sessions, snapshot IDs, artifact allocation,
artifact persistence, retention, and events. The interactive driver owns
top-level-window discovery, UI Automation traversal, Windows Graphics Capture,
and the `PrintWindow` fallback. Daemon-to-driver calls use a second protected
named pipe scoped to the same user SID and Terminal Session ID.

Public Windows window IDs are opaque strings. Public element coordinates are
physical pixels in the actual captured window image, with `(0, 0)` at its
top-left. DPI is metadata (`screen.scale`) and is not applied to coordinates a
second time.

Snapshots expire after 30 minutes and are capped at 128 per session using LRU
eviction. Closing a session evicts its snapshots. Artifact lifetime is
independent: artifacts remain under `%LOCALAPPDATA%\ADH\artifacts` (or
`ADH_DATA_ROOT`) for 30 days and are written atomically.

The Stage 3 integration gate uses a real Notepad fixture and verifies all four
`include_screenshot` / `include_tree` combinations. Its stable fixture remains
under `<ADH_DATA_ROOT>\fixtures` so Notepad session restore never references a
deleted temporary file. Run it only after building and installing the fixed
Windows product-shaped payload:

```powershell
$env:ADH_RUN_WINDOWS_INTEGRATION = "1"
$env:PYTHONPATH = "$PWD\.test-deps"
.\.venv\Scripts\python.exe -m pytest `
  tests\integration\windows\test_stage3_notepad.py -q
```

The canonical `S1-01` execution through the trusted cell runner remains a Stage
6 gate; Stage 3 supplies and verifies the underlying native/SDK capability.
