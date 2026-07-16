# Agent Desktop Harness

Agent Desktop Harness, abbreviated as ADH, is a design-stage project for native desktop computer use by AI agents.

The project focuses on a cross-platform CLI/MCP architecture for controlling real desktop applications on macOS and Windows. CLI and MCP are equal Python code-first adapters over one Python Execution Service; Robot Framework directly reuses the same Computer SDK and daemon protocol without going through the cell worker. The planned CLI does not expose isolated desktop-action commands.

## Current Status

This repository contains design/research documents, a macOS development MVP CLI, and a machine-readable cross-platform smoke registry with concrete Python code-first case scripts. The Windows Rust daemon/driver and the shared Python code-first CLI/MCP execution service are currently design-stage work, so registry discovery/validation works now while real code-first case execution remains gated on that runtime.

## Design Docs

Start here:

- `docs/design/README.md`
- `docs/design/agent-computer-use-cli-project-design.md`
- `docs/reference/computer-sdk-api.md`

Core design topics:

- Public Computer SDK and MCP API reference: `docs/reference/computer-sdk-api.md`
- Canonical event log API: `docs/reference/event-log-api.md`
- Robot Framework library API: `docs/reference/robot-library-api.md`
- macOS architecture: `docs/design/agent-computer-use-macos-platform-design.md`
- Normative Windows implementation plan: `docs/design/agent-computer-use-windows-implementation-plan.md`
- Windows architecture: `docs/design/agent-computer-use-windows-platform-design.md`
- Windows Python code-first CLI/MCP execution: `docs/design/agent-computer-use-windows-python-execution-design.md`
- Python runtime and cross-channel packaging: `docs/design/agent-computer-use-python-runtime-packaging-design.md`
- MCP/CLI skill progressive disclosure: `docs/design/agent-computer-use-progressive-disclosure-design.md`
- Element indexing and observe truncation: `docs/design/agent-computer-use-element-index-system-design.md`
- Release, installation, and permissions: `docs/design/agent-computer-use-release-permission-playbook.md`

Supporting material:

- `docs/adh-release-scaffold/`
- `docs/clawdcursor-windows-macos-diff.md`
- `docs/cua-windows-macos-diff.md`
- `docs/computer-use-harness/`

## Naming

The project name is:

```text
Agent Desktop Harness
```

The short name is:

```text
ADH
```

The planned CLI name remains:

```text
adh
```

