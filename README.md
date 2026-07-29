# Agent Desktop Harness

Agent Desktop Harness, abbreviated as ADH, provides native desktop computer use for AI agents.

The project focuses on a cross-platform CLI/MCP architecture for controlling real desktop applications on macOS and Windows. CLI and MCP are equal Python code-first adapters over one Python Execution Service; Robot Framework directly reuses the same Computer SDK and daemon protocol without going through the cell worker. The planned CLI does not expose isolated desktop-action commands.

## Current Status

The Windows Stage 8 runtime and Stage 7 Windows x64 packaging implementation are present: Rust daemon/driver, daemon-owned persistent Python workers, a native noninteractive CLI fast path, shared CLI/MCP execution, canonical event chains, a progressively disclosed `skills/adh` agent reference, PE version resources, explicit unsigned-alpha identity, layered manifests, SBOM/notices, deterministic ZIP packaging, a self-contained per-user installer, WinGet manifests, npm staging, and local/remote clean-VM gates. Separate `adh.exe` invocations reuse the current CLI session by default; explicit and ephemeral session modes remain available. Authenticode is on hold; the Windows alpha requires checksummed artifacts and the fixed Windows 11 build 26100 interactive VM gate.

After a release has been accepted into the WinGet community repository, the preferred Windows install is:

```powershell
winget install --id ADHProject.ADH --exact
adh start
adh doctor --json
adh install agent --client codex --scope user
```

Without WinGet, a public latest release can be installed through the checksummed bootstrap:

```powershell
irm https://github.com/xuyw1997/agent-desktop-harness/releases/latest/download/install.ps1 | iex
```

The bootstrap downloads the fixed `adh-windows-x64-installer.exe` asset and its SHA-256 sidecar, verifies the exact bytes, and then runs the self-contained per-user installer. ADH installs under `%LOCALAPPDATA%\Programs\ADH`, adds the payload directory to the user PATH, and preserves `%LOCALAPPDATA%\ADH` when uninstalled. npm remains a secondary channel for users who already have the pinned Node/npm toolchain.

Key Windows development checks:

```text
adh python --code "6 * 7"
adh python session current
scripts/dev/windows/benchmark.cmd
adh dev run_python --file tests/smoke/scripts/S1-06.py
adh dev smoke run --tier S0 --platform windows
adh dev smoke run --tier S1 --platform windows
scripts/release/build-windows.ps1 -Offline
scripts/release/verify-windows.ps1
scripts/release/package-windows.ps1
```

`scripts/release/sign-windows.ps1` remains available as an optional future step when an Authenticode certificate is available.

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

