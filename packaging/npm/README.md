# ADH Windows x64

This package contains the unsigned ADH Windows x64 packaging-alpha payload and its pinned CPython 3.12 runtime.
Authenticode is currently on hold; verify the package checksum and only install artifacts from the official ADH release.
It does not use a system Python installation. Run `adh dev doctor --json` after installation.
The agent reference skill is distributed in `dist/windows/x64/skills/adh` and copied to the stable ADH install root.
After installation, run `adh install agent --client codex --scope user` to atomically install the shared skill at `~/.agents/skills/adh`, register the selected agent host's MCP connection, and probe its four-tool inventory. Restart the agent host afterward.
Noninteractive `adh python --code` and `--file` calls use the native CLI fast path and reuse the daemon-owned current session; use `--ephemeral` for one-shot execution.
