import fs from "node:fs";
import path from "node:path";

const root = path.resolve(process.argv[2] ?? ".");
const required = [
  "package.json",
  "bin/adh",
  "scripts/postinstall.mjs",
  "scripts/install/install.sh",
  "scripts/npm/build-packages.mjs",
  "scripts/release/check-version-consistency.sh",
  "scripts/release/sync-macos-info-plist-version.sh",
  "scripts/release/build-macos.sh",
  "scripts/release/import-macos-cert.sh",
  "scripts/release/codesign-macos.sh",
  "scripts/release/check-macos-app-identity.sh",
  "scripts/release/notarize-macos.sh",
  "scripts/release/package-macos.sh",
  "scripts/release/generate-checksums.sh",
  "scripts/release/generate-sbom.mjs",
  "scripts/release/build-windows.ps1",
  "scripts/release/sign-windows.ps1",
  "scripts/release/update-homebrew-cask.sh",
  "scripts/release/check-npm-package.mjs",
  "scripts/release/check-runtime-artifacts.mjs",
  "scripts/release/check-release-artifacts.mjs",
  "scripts/release/check-local.sh",
  "scripts/release/verify-macos.sh",
  "scripts/e2e/macos-permission-onboarding.sh",
  "docs/macos-tcc-repair-runbook.md",
  "tests/test-launcher-static.mjs",
  "tests/test-npm-launcher-repair.mjs",
  "tests/test-install-script.mjs",
  "tests/test-update-homebrew-cask.mjs",
  "tests/test-package-macos.mjs",
  "tests/test-sync-macos-info-plist-version.mjs",
  "tests/test-npm-pack-dry-run.mjs",
  "tests/test-e2e-dry-run.mjs",
  "tests/test-runtime-artifacts.mjs",
  "tests/test-macos-app-identity.mjs",
  "tests/test-release-artifacts.mjs",
  "tests/test-repair-runbook.mjs",
  "tests/test-macos-grant-repair-static.mjs",
  "packaging/homebrew/Casks/adh.rb",
  "native/macos/PermissionDiagnostics.swift",
  "native/macos/ADH.entitlements",
  "native/macos/Package.swift",
  "native/macos/Sources/ADH/main.swift",
  "native/macos/Sources/ADH/PermissionDiagnostics.swift",
  "native/macos/Sources/ADH/OnboardingWindow.swift",
  "native/macos/Resources/Info.plist",
  ".github/workflows/release.yml",
];

const missing = required.filter((file) => !fs.existsSync(path.join(root, file)));
if (missing.length) {
  console.error("Missing scaffold files:");
  for (const file of missing) console.error(`- ${file}`);
  process.exit(1);
}

const workflow = fs.readFileSync(path.join(root, ".github/workflows/release.yml"), "utf8");
const directWorkflowOptional = new Set([
  "scripts/postinstall.mjs",
  "scripts/install/install.sh",
  "scripts/e2e/macos-permission-onboarding.sh",
  "scripts/release/sync-macos-info-plist-version.sh",
  "scripts/release/check-local.sh",
]);
for (const file of required.filter((file) => file.startsWith("scripts/"))) {
  if (directWorkflowOptional.has(file)) continue;
  if (!workflow.includes(file) && !file.includes("check-scaffold-complete")) {
    console.warn(`Workflow does not reference ${file}; this may be intentional.`);
  }
}

console.log(`ADH release scaffold complete: ${required.length} required files present.`);
