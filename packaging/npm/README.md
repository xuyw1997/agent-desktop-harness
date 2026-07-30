# ADH Windows x64

This package contains the unsigned ADH Windows x64 packaging-alpha payload and its pinned CPython 3.12 runtime.
Authenticode is currently on hold; verify the package checksum and only install artifacts from the official ADH release.
It does not use a system Python installation. Run `adh doctor --json` after installation.
The agent reference skill is distributed in `dist/windows/x64/skills/adh` and copied to the stable ADH install root.
After installation, run `adh install agent --client codex --scope user` to atomically install the shared skill at `~/.agents/skills/adh`, register the selected agent host's MCP connection, and probe its seven-tool inventory. Restart the agent host afterward.
`adh run_python --code` and `--file` use the native CLI fast path and reuse the daemon-owned current session. The CLI execution names exactly match the four MCP tools: `start_session`, `run_python`, `reset_python`, and `close_session`.
