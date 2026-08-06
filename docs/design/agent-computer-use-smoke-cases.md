# ADH Windows smoke cases

Status: Windows x64 alpha baseline
Updated: 2026-08-06

`tests/smoke/cases.yaml` is the canonical machine-readable smoke inventory.
The registry uses the JSON-compatible YAML 1.2 subset so the bootstrap tooling
can validate it with the Python standard library before third-party packages are
staged. Fixtures and cleanup strategies live beside it in `fixtures.json` and
`cleanups.json`.

## 1. Principles

- Every release channel consumes the same case registry.
- Desktop work runs through the shared trusted-Python Execution Service.
- The runner owns fixture startup, exact-window selection, timeout, result
  collection, and idempotent cleanup.
- Cases use independent session identities and write only below the ADH data root.
- Markdown is explanatory; the registry remains the execution source of truth.

## 2. Registry contract

Every case defines a stable ID and name, `S0` or `S1` tier, Windows platform,
required capabilities, fixture, timeout, cleanup strategy, executable script,
executor type, and human-readable purpose. Optional resources must resolve
inside the repository.

The validator rejects duplicate or malformed IDs, unknown platforms,
capabilities, fixtures, cleanups, and executors, invalid timeouts, escaping
paths, missing scripts, and Python syntax errors.

## 3. Runner

```powershell
scripts\windows\smoke.cmd list --platform windows
scripts\windows\smoke.cmd validate
scripts\windows\smoke.cmd docs --check
scripts\windows\smoke.cmd run S1-03
scripts\windows\smoke.cmd run --tier S1 --platform windows
```

The smoke wrapper is repository orchestration, not a second product desktop
API. Actual desktop operations remain `computer.*` calls inside the case's
trusted Python cell.

## 4. Canonical inventory

The following table must stay synchronized with `tests/smoke/cases.yaml`.

| ID | Tier | Platform | Fixture | Purpose |
|---|---|---|---|---|
| S0-01 | S0 | Windows | none | Runtime and DoctorReport identity |
| S0-02 | S0 | Windows | none | Daemon, driver, and named-pipe readiness |
| S1-01 | S1 | Windows | platform editor | Requested tree and screenshot artifacts |
| S1-02 | S1 | Windows | platform editor | ElementRef click/type/verify loop |
| S1-03 | S1 | Windows | Notepad | UIA observation, screenshot, and text input |
| S1-04 | S1 | Windows | Calculator | Bounded Python loop and semantic actions |
| S1-06 | S1 | Windows | none | Trusted Python import, file, and subprocess capabilities |
| S1-07 | S1 | Windows | platform editor | CLI/MCP CellResult and event parity |

## 5. Required assertions

### Runtime identity

`S0-01` requires a ready DoctorReport with no error issue. The CLI, daemon,
driver, worker, and runtime manifest must independently report the same
`adh_version` and `runtime_id`. Any mismatch blocks execution and release.

`S0-02` verifies that the Windows user-session daemon, driver, and canonical
named pipe are reachable before desktop actions begin.

### Observation and actions

- `include_tree` and `include_screenshot` precisely control acquisition and artifacts.
- ElementRef values remain bound to their source snapshot.
- Naked element indexes and stale references are rejected.
- Bounds and points use the observation's screenshot-pixel coordinate space.
- Failed actions raise structured errors and stop uncaught cell execution.
- Recovery requires a fresh observation before further state-changing actions.

### Adapter parity

`S1-07` requires successful CLI and MCP cells, expected action child events,
no hidden partial effects, and resolvable canonical event IDs. Two matching
failures do not count as parity success.

## 6. Data and artifacts

All outputs live below `%LOCALAPPDATA%\ADH`, including session data, canonical
events, smoke-run metadata, screenshots, trees, and Robot reports. Cases must
not create a second product data root or write into the immutable install tree.

## 7. CI gate

The Windows release gate builds the canonical x64 payload once, packages all
channels from that payload, and runs the applicable S0/S1 inventory in an
interactive unlocked Windows environment. Registry validation, generated
documentation drift, capability drift, cleanup results, and runtime identity are
blocking checks.
