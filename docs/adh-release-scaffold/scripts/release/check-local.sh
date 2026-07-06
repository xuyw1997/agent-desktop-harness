#!/usr/bin/env bash
set -euo pipefail

node --check bin/adh
node --check scripts/postinstall.mjs
node --check scripts/npm/build-packages.mjs
node --check scripts/release/check-npm-package.mjs
node --check scripts/release/check-runtime-artifacts.mjs
node --check scripts/release/check-release-artifacts.mjs
node --check scripts/release/check-scaffold-complete.mjs
node --check scripts/release/generate-sbom.mjs

bash -n scripts/install/install.sh
bash -n scripts/release/*.sh
bash -n scripts/e2e/*.sh

plutil -lint native/macos/ADH.entitlements
plutil -lint native/macos/Resources/Info.plist
ruby -c packaging/homebrew/Casks/adh.rb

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
node tests/test-launcher-static.mjs
node tests/test-npm-launcher-repair.mjs
node scripts/release/check-scaffold-complete.mjs .
node scripts/release/check-npm-package.mjs .

echo "ADH local release scaffold checks passed."
