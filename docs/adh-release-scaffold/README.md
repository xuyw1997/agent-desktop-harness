# ADH Release Scaffold

This scaffold contains copy-ready release and macOS permission templates for ADH.

It is intentionally not a complete product implementation. It is a starting set of files for a real repository that wants:

- one-line install through Homebrew Cask
- one-line install through npm
- a stable macOS `ADH.app` TCC identity
- `adh grant` onboarding for Accessibility and Screen Recording
- release gates for codesign, notarization, npm packaging, and Homebrew audit

Expected user paths:

```bash
brew install --cask adh-dev/tap/adh
adh grant
adh doctor
```

```bash
npm install -g @adhq/adh
adh grant
adh doctor --json
```

Important macOS rule:

```text
The CLI is only a launcher/proxy. AX, ScreenCaptureKit, and targeted input must run inside stable signed ADH.app.
```

Files:

```text
package.json                         npm package metadata template
bin/adh                              cross-platform npm launcher
scripts/postinstall.mjs              prepares ~/Applications/ADH.app on npm install
scripts/install/install.sh           curl installer template
scripts/npm/build-packages.mjs       stages the npm package
packaging/homebrew/Casks/adh.rb      Homebrew Cask template
native/macos/PermissionDiagnostics.swift
native/macos/Package.swift
native/macos/Sources/ADH/main.swift
native/macos/Sources/ADH/PermissionDiagnostics.swift
native/macos/Sources/ADH/OnboardingWindow.swift
native/macos/Resources/Info.plist
native/macos/ADH.entitlements
.github/workflows/release.yml        release workflow template
scripts/release/check-npm-package.mjs
scripts/release/check-runtime-artifacts.mjs
scripts/release/check-release-artifacts.mjs
scripts/release/check-scaffold-complete.mjs
scripts/release/check-local.sh
scripts/release/check-version-consistency.sh
scripts/release/sync-macos-info-plist-version.sh
scripts/release/build-macos.sh
scripts/release/import-macos-cert.sh
scripts/release/codesign-macos.sh
scripts/release/check-macos-app-identity.sh
scripts/release/notarize-macos.sh
scripts/release/package-macos.sh
scripts/release/generate-checksums.sh
scripts/release/generate-sbom.mjs
scripts/release/build-windows.ps1
scripts/release/sign-windows.ps1
scripts/release/update-homebrew-cask.sh
scripts/release/verify-macos.sh
scripts/e2e/macos-permission-onboarding.sh
docs/macos-tcc-repair-runbook.md
tests/test-launcher-static.mjs
tests/test-npm-launcher-repair.mjs
tests/test-install-script.mjs
tests/test-update-homebrew-cask.mjs
tests/test-package-macos.mjs
tests/test-sync-macos-info-plist-version.mjs
tests/test-npm-pack-dry-run.mjs
tests/test-e2e-dry-run.mjs
tests/test-runtime-artifacts.mjs
tests/test-macos-app-identity.mjs
tests/test-release-artifacts.mjs
tests/test-repair-runbook.mjs
tests/test-macos-grant-repair-static.mjs
```

Local scaffold checks:

```bash
scripts/release/check-local.sh
```

Individual checks:

```bash
node scripts/release/check-scaffold-complete.mjs .
node scripts/release/check-npm-package.mjs .
node --check scripts/release/check-runtime-artifacts.mjs
node --check scripts/release/check-release-artifacts.mjs
node --check scripts/release/generate-sbom.mjs
node tests/test-launcher-static.mjs
node tests/test-npm-launcher-repair.mjs
node tests/test-install-script.mjs
node tests/test-update-homebrew-cask.mjs
node tests/test-package-macos.mjs
node tests/test-sync-macos-info-plist-version.mjs
node tests/test-npm-pack-dry-run.mjs
node tests/test-e2e-dry-run.mjs
node tests/test-runtime-artifacts.mjs
node tests/test-macos-app-identity.mjs
node tests/test-release-artifacts.mjs
node tests/test-repair-runbook.mjs
node tests/test-macos-grant-repair-static.mjs
bash -n scripts/release/*.sh scripts/e2e/*.sh
bash -n scripts/install/install.sh
plutil -lint native/macos/ADH.entitlements
plutil -lint native/macos/Resources/Info.plist
ruby -c packaging/homebrew/Casks/adh.rb
```

Minimal macOS app-agent build:

```bash
scripts/release/build-macos.sh
dist/release/github/ADH.app/Contents/MacOS/adh grant --status --json
```
