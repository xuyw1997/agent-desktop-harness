# Agent Desktop Harness

Agent Desktop Harness, abbreviated as ADH, is a design-stage project for native desktop computer use by AI agents.

The project focuses on a cross-platform CLI/MCP architecture for controlling real desktop applications on macOS and Windows, with a small public tool surface for agents, richer CLI/debug capabilities for developers, and an auditable path from exploratory agent sessions to reusable automation.

## Current Status

This repository currently contains design and research documents. Implementation code has not been started in this repo.

## Design Docs

Start here:

- `docs/design/README.md`
- `docs/design/agent-computer-use-cli-project-design.md`

Core design topics:

- macOS architecture: `docs/design/agent-computer-use-macos-platform-design.md`
- Windows architecture: `docs/design/agent-computer-use-windows-platform-design.md`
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

