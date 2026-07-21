# Windows Stage 7 unsigned-alpha release runbook

Stage 7 produces one canonical Windows x64 payload that can be distributed and installed through ZIP and npm. ZIP and npm jobs consume that payload byte-for-byte; they never rebuild it.

The canonical payload includes the `skills/adh` agent reference skill. ZIP and
npm consumers receive the same skill files covered by the payload manifest and
SBOM; `adh dev install-windows --user` copies them to the stable install root.
The payload also includes the Stage 8 daemon-owned persistent worker and native
noninteractive CLI fast path. Package verification must exercise separate CLI
processes that preserve the same session, worker generation, and globals.

Authenticode is explicitly on hold for this alpha. The payload manifest records `code_signing.required=false` and the actual `signed` or `unsigned` state of every ADH executable. An unsigned payload is allowed, but mixed or invalid signing states are rejected. SHA-256 checksums, the payload manifest, SBOM, pinned runtime inputs, and clean-VM installation tests remain mandatory.

Required release inputs:

- Visual Studio Build Tools and Windows SDK for x64
- repository Rust toolchain and fixed `native/windows/target`
- locked CPython/base-package cache, or network access to the pinned checksummed artifacts
- Node.js 24 with npm 11
- a clean interactive Windows 11 24H2/build 26100 x64 VM with fixed `en-US`, 100% DPI, and an unlocked desktop

No certificate or signing environment variables are required for the unsigned alpha.

Build, verify, and package:

```powershell
scripts/release/build-windows.ps1 -Offline
scripts/release/verify-windows.ps1
scripts/release/package-windows.ps1
```

The existing `scripts/release/sign-windows.ps1` is retained for later. When Authenticode resumes, configure the certificate, publisher, and RFC 3161 timestamp URL, run the signing step before verification, and use `verify-windows.ps1 -RequireAuthenticode` plus `package-windows.ps1 -RequireAuthenticode` to restore the fail-closed signed-release gate.

Outputs:

```text
dist/release/windows/x64/              canonical unsigned-alpha payload
dist/release/windows/x64/skills/adh/   agent reference skill
dist/release/symbols/windows/x64/      private PDB artifact
dist/release/github/*.zip              deterministic Windows ZIP
dist/npm-staging/adh/                  npm staging tree
dist/release/npm/*.tgz                 exact tested/published npm package
```

The final interactive gate is `scripts/e2e/windows-package-gate.ps1`. It checks release-mode Doctor readiness, all nine first-usable methods, deferred methods/options, all eight Windows canonical smoke cases, install-root immutability, ZIP deletion/reinstall boundaries, and npm running-process/uninstall behavior.
