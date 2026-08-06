# ADH design documents

Updated: 2026-08-06

This directory contains the design and implementation contracts for the ADH
Windows computer-use CLI, MCP server, Computer SDK, and RPA runtime. ADH no
longer contains a macOS runtime. The sibling macOS project is
[accio-cu](https://github.com/Accio-org/accio-cu).

## Reading order

1. `agent-computer-use-cli-project-design.md`
   - Product boundaries, architecture, CLI/MCP/RPA relationships, and core decisions.
2. `agent-computer-use-windows-implementation-plan.md`
   - The normative Windows implementation plan, stages, modules, tests, and exit gates.
3. `agent-computer-use-windows-platform-design.md`
   - Windows capabilities, action paths, diagnostics, and permission boundaries.
4. `agent-computer-use-windows-python-execution-design.md`
   - Persistent trusted-Python sessions and the shared Computer SDK used by CLI, MCP, and RPA.
5. `agent-computer-use-python-runtime-packaging-design.md`
   - The pinned Python 3.12 runtime, supply chain, release channels, SBOM, and update gates.
6. `agent-computer-use-windows-runtime-design.md`
   - Native Windows process boundaries and the responsibilities of the daemon, driver, and protocol crates.
7. `agent-computer-use-windows-dispatch-design.md`
   - Background-first dispatch, foreground fallbacks, coordinate spaces, and audit logging.
8. `agent-computer-use-windows-single-runtime-design.md`
   - Runtime identity, doctor/repair, canonical smoke, release artifacts, signing, and CI gates.
9. `agent-computer-use-progressive-disclosure-design.md`
   - Equivalent CLI/MCP execution surfaces and progressive disclosure for agents.
10. `agent-computer-use-element-index-system-design.md`
    - Snapshot-bound element indexes, tree output, truncation, and search behavior.
11. `agent-computer-use-rpa-authoring-design.md`
    - Agent-authored Robot/Python RPA validation, execution, debugging, and packaging.
12. `agent-computer-use-rpa-challenge-input-forms-design.md`
    - Follow-up design for the dynamic Input Forms RPA challenge.
13. `agent-computer-use-smoke-cases.md`
    - The machine-readable Windows smoke registry, runner, S0/S1 cases, and CI gates.
14. `agent-computer-use-windows-codex-integration-resolution.md`
    - Resolutions for session, MCP, artifact, sandbox, and performance issues found in real Codex tasks.

## API references

- `../reference/computer-sdk-api.md`: public Computer SDK methods, DTOs, defaults, errors, and adapter mapping.
- `../reference/doctor-report-api.md`: DoctorReport, issues, install identity, runtime identity, and diagnostics.
- `../reference/event-log-api.md`: canonical event envelopes, child events, and artifact references.
- `../reference/robot-library-api.md`: the fixed Robot runner and keyword/session/error/event contracts.

When a design overview conflicts with a reference document, the reference
document is authoritative.
