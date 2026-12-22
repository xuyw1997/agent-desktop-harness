# ADH Windows x64

The npm launcher supports Node.js 22 and 24. This release includes ADH 0.1.10.
The release build toolchain remains Node.js 24/npm 11; users may run Node.js 22.

During desktop control, ADH displays a localized banner and a softly animated
blue screen border. Press Esc to stop control. User cancellation is reported as
`desktop_control_stopped`, is not retryable, and requires a new user request to resume.

This package contains the unsigned ADH Windows x64 packaging-alpha payload and its pinned CPython 3.12 runtime.
Authenticode is currently on hold; verify the package checksum and only install artifacts from the official ADH release.
It does not use a system Python installation. Run `adh doctor --json` after installation.
The agent reference skill is distributed in `dist/windows/x64/skills/adh` and copied to the stable ADH install root.
After installation, run `adh install agent --client codex --scope user` to atomically install the shared skill at `~/.agents/skills/adh`, register the selected agent host's MCP connection, and probe its seven-tool inventory. Restart the agent host afterward.
`adh run_python --code` and `--file` use the native CLI fast path and reuse the daemon-owned current session. The CLI execution names exactly match the four MCP tools: `start_session`, `run_python`, `reset_python`, and `close_session`.
