# ADH Python runtime and packaging design

Status: Windows x64 alpha baseline
Updated: 2026-08-06

This document defines the Python runtime shared by the ADH CLI, MCP server,
Computer SDK, Robot Framework runner, and RPA execution on Windows.

## 1. Decisions

- Official packages carry a pinned CPython 3.12 runtime.
- Product execution never depends on a system Python installation.
- CLI, MCP, Robot, and RPA use the same runtime and base-package lock.
- The installed base runtime is immutable; writable state belongs under
  `%LOCALAPPDATA%\ADH`.
- A trusted worker is a lifecycle boundary, not a hostile-code sandbox.
- Every component reports one exact `adh_version` and `runtime_id`.

Repository development wrappers may use a developer-selected host Python for
tests and build tooling. That exception never applies to installed product
execution.

## 2. Runtime architecture

```text
adh.exe / MCP server
        |
        v
user-session daemon
        |
        v
Python worker launcher
        |
        v
pinned CPython 3.12
  |-- immutable base packages
  |-- ADH Python package
  |-- Computer SDK
  `-- Robot/RPA runtime
```

The daemon owns worker creation, session identity, timeouts, cancellation,
result collection, and canonical child events. The native launcher starts the
exact interpreter recorded by the runtime manifest.

## 3. Installed layout

```text
<install-root>/
  adh.exe
  adhd.exe
  adh-windows-driver.exe
  adh-python-worker-launcher.exe
  python-runtime/
    python.exe
    python312.dll
    base-packages/
  adh/
  skills/adh/
  runtime-manifest.json
  THIRD_PARTY_NOTICES.txt
```

Writable data is separate:

```text
%LOCALAPPDATA%\ADH\
  sessions/
  logs/
  artifacts/
  rpa-output/
  smoke/
```

No execution path may write `__pycache__`, pip caches, session artifacts, Robot
reports, or temporary source into the install root.

## 4. Base runtime contents

The base package set is defined by
`packaging/python-base-requirements.lock` and its schema. It contains only the
packages required by the product adapters and fixed RPA runner. User workflows
do not mutate this environment with runtime `pip install` operations.

The runtime source and archive identity are pinned in
`packaging/python-runtime.lock.json`. Hash verification is mandatory before an
archive is staged or packaged.

## 5. Runtime identity

`packaging/runtime-manifest.json` is generated deterministically from the ADH
version, Python runtime lock, base-package lock, platform, and architecture. The
resulting `runtime_id` identifies the complete executable environment rather
than only the Python version.

The CLI, daemon, driver, worker, and manifest are probed independently. A
release or installed runtime is not ready if their reported versions or runtime
identities disagree.

## 6. Trusted execution boundary

Trusted Python supports normal imports, file IO, subprocesses, and network
libraries required for agent orchestration. It must therefore execute only code
authorized by the agent host and user. ADH provides deterministic lifecycle,
audit events, output bounds, and desktop policy; it does not claim to contain
arbitrary malicious Python.

Worker processes are tied to daemon-owned sessions. Reset and close operations
terminate the worker state, and abnormal exits produce structured diagnostics
rather than silently creating a replacement execution path.

## 7. Build and supply chain

The release pipeline performs these steps:

1. Validate runtime and base-package locks against their schemas.
2. Fetch the exact pinned CPython archive and verify its SHA-256.
3. Stage the immutable runtime and locked base packages.
4. Build the pinned Rust workspace and Python package.
5. Generate and compare protocol capabilities and error codes.
6. Create one canonical Windows x64 payload.
7. Generate payload manifests, checksums, SBOM data, and third-party notices.
8. Verify the unsigned or signed payload according to the release policy.
9. Package ZIP, installer, npm, and WinGet inputs from that same payload.
10. Exercise install, doctor, smoke, and uninstall gates.

Build caches, credentials, symbols intended for private diagnostics, and local
development state are not part of public channel payloads.

## 8. Release channels

| Channel | Payload | Intended use |
|---|---|---|
| GitHub ZIP | canonical Windows x64 payload | portable inspection and manual installation |
| Windows installer | same payload plus installer metadata | normal user installation |
| npm | launcher plus the same payload | Node-based agent environments |
| WinGet | manifests referencing the tested installer | Windows package management |

All channels must produce the same runtime identity. Channel-specific launchers
may locate, install, repair, or uninstall the payload, but they may not rebuild
or modify its Python environment.

## 9. Doctor and repair

`adh doctor --json` reports install channel, install root, runtime identity,
component identities, worker readiness, daemon/driver state, and an actionable
`next_action`. Missing or mismatched runtime files produce a repair instruction;
they never trigger fallback to host Python.

Repair installs a complete verified payload. In-place mutation of individual
base packages is unsupported because it would invalidate runtime identity and
make channel behavior non-reproducible.

## 10. Release gates

A release candidate must pass:

- schema and lock validation;
- generated-code drift checks;
- Python contract tests and Rust workspace tests;
- payload manifest, checksum, SBOM, and notice verification;
- ZIP, installer, npm, and WinGet package validation;
- clean interactive Windows install/doctor/canonical-smoke/uninstall tests;
- verification that no system Python is required or selected.

Windows ARM64 remains unavailable until it has its own complete toolchain,
signed artifacts, package manifests, and real-machine smoke gates. Placeholder
packages are not published.

## 11. Non-goals

- Installing workflow dependencies dynamically into the base runtime.
- Treating the trusted Python worker as a security sandbox.
- Maintaining different Python dependency sets for CLI, MCP, and RPA.
- Falling back to an arbitrary `python.exe` on `PATH`.
- Building independently divergent payloads for each distribution channel.
