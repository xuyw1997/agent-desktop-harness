# Agent Desktop Harness architecture

Status: Windows alpha design baseline
Updated: 2026-08-06

ADH is a Windows computer-use runtime for AI agents. It exposes one capability
set through CLI and MCP, provides a typed Python Computer SDK, and runs reusable
Robot Framework RPA. The repository contains only the Windows implementation;
the sibling macOS project is
[accio-cu](https://github.com/Accio-org/accio-cu).

## 1. Product boundary

ADH controls the visible Windows desktop, not only browser content. An agent can
discover applications and windows, observe UI Automation trees and screenshots,
act on snapshot-bound elements, orchestrate several applications in one Python
cell, and turn a proven workflow into validated RPA source.

The public product surface is:

- `adh` for lifecycle, diagnostics, trusted-Python execution, RPA, and agent installation;
- an MCP server exposing the same execution and RPA capabilities to sandboxed agents;
- `adh.sdk.Computer`, the typed desktop API used inside trusted Python;
- the fixed ADH Robot Framework library and runner;
- canonical event logs and retained artifacts for diagnosis and evidence.

ADH does not expose a growing collection of one-action CLI or MCP tools. Desktop
actions belong inside a bounded Python cell or a validated Robot task so agents
can observe, act, verify, recover, and clean up coherently.

## 2. CLI and MCP equivalence

CLI and MCP are equivalent adapters over the same daemon-owned execution
service. They share session semantics, request/response DTOs, error codes,
artifacts, event logs, and safety behavior.

MCP is the preferred integration for agents running in a security sandbox
because the host manages the trusted connection without requiring direct named-
pipe or process access. CLI is appropriate for users, scripts, CI, and agents
that have been deliberately granted unsandboxed host access.

The execution surface consists of:

- `start_session`
- `run_python`
- `reset_python`
- `close_session`

The RPA surface consists of validation and execution of an explicit workspace.
Neither adapter generates business workflow source from session history.

## 3. Runtime architecture

```text
Agent or user
  |-- CLI adapter
  `-- MCP adapter
          |
          v
Windows user-session daemon
  |-- session registry
  |-- trusted Python worker supervisor
  |-- canonical event and artifact services
  `-- native driver supervisor
          |
          v
Windows driver
  |-- app and window discovery
  |-- UI Automation observation and actions
  |-- screenshot capture and coordinate mapping
  `-- controlled foreground/global-input fallbacks
```

The daemon owns lifecycle, sessions, runtime identity, logging, and routing. The
driver owns Windows-native desktop interaction. Python adapters never bypass the
daemon to create a second execution path.

## 4. Repository layout

```text
adh/                    Python adapters, SDK, execution service, Robot/RPA
native/windows/         Rust daemon, driver, protocol, CLI, and launcher
packaging/              Runtime locks, schemas, installer, and channel metadata
scripts/windows/        Development and diagnostic wrappers
scripts/release/        Windows build, sign, package, and verification pipeline
tests/                  Contract, integration, RPA, and canonical smoke tests
skills/adh/             Agent-facing workflow instructions shipped with ADH
tools/codegen/           Protocol-derived Python/Rust/reference generation
tools/packaging/         Deterministic release construction and verification
```

`native/windows` and `adh` are deliberately separate. Rust provides the stable
Windows process and security boundary; Python provides high-level orchestration
and agent-facing APIs. Both consume the same protocol and generated capability
inventory.

## 5. Observation and action model

An Observation binds UI elements to a particular snapshot. Agents act through
an `ElementRef` derived from that Observation rather than persisting a naked
element index or guessed screen coordinate. Every desktop action records its
resolved target, chosen action path, outcome, verification state, and recovery
information.

Preferred dispatch order is semantic and background-capable first, followed by
bounded foreground or physical-input fallbacks when the target and policy allow
them. A new observation is required after state-changing actions or recovery.

## 6. Trusted Python

Each execution session owns a persistent trusted Python worker. This is a
productivity and lifecycle boundary, not a security sandbox. Agent hosts remain
responsible for authorization before submitting consequential code or data.

The pinned runtime and base packages are immutable release inputs. CLI, MCP,
Robot, and RPA all report the same `adh_version` and `runtime_id`; mismatches are
blocking diagnostic and release failures.

## 7. Agent-authored RPA

Reusable automation is ordinary source code in an explicit workspace:

```text
workflow/
  task.robot
  defaults.yaml
  variables.schema.json
  helpers.py             # optional
  testdata/              # optional
```

The authoring loop is discover, implement, validate, run, inspect evidence, and
refine. Validation blocks syntax errors, invalid imports and schemas, persisted
ephemeral references, likely secrets, unsafe output paths, and untraceable
coordinates. Runtime execution uses a fresh output directory and produces Robot
reports, canonical events, and retained failure artifacts.

## 8. Logging and artifacts

Canonical events are daemon-owned. Python cells, individual desktop actions,
Robot keywords, and RPA runs share one event envelope and parent/child identity
model. Screenshots, trees, element data, reports, and dumps are stored as
artifacts and referenced by metadata rather than embedded indiscriminately in
logs.

Logs must be sufficient to answer what the agent requested, what target was
resolved, which native path ran, what effect occurred, and what recovery is
safe. Secrets and unrelated application content must not be persisted.

## 9. Safety model

ADH enforces target and platform policy but does not replace the host agent's
confirmation policy. Credential and secure-desktop surfaces are denied. Global
input is a controlled fallback, never the default. Consequential external
actions require authorization at the agent-host layer immediately before the
commit step.

## 10. Release model

Windows x64 is the only supported release target. A canonical payload is built
once and then consumed by ZIP, installer, npm, and WinGet packaging. Release
verification checks runtime identity, checksums, SBOM and notice inputs,
capability generation, package contents, install/uninstall behavior, and
canonical smoke on an interactive Windows environment.

The installer and package channels must never silently fall back to system
Python or construct different payloads per channel.

## 11. Normative documents

This document defines the high-level architecture. Detailed behavior is
normative in:

- `../reference/computer-sdk-api.md`
- `../reference/doctor-report-api.md`
- `../reference/event-log-api.md`
- `../reference/robot-library-api.md`
- `agent-computer-use-windows-implementation-plan.md`
- `agent-computer-use-windows-runtime-design.md`
- `agent-computer-use-windows-dispatch-design.md`
- `agent-computer-use-rpa-authoring-design.md`

When this overview conflicts with a reference document or generated protocol
inventory, the reference or generated inventory wins.
