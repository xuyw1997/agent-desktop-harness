import fs from "node:fs";
import path from "node:path";

const main = fs.readFileSync(path.resolve("native/macos/Sources/ADH/main.swift"), "utf8");
const diagnostics = fs.readFileSync(
  path.resolve("native/macos/Sources/ADH/PermissionDiagnostics.swift"),
  "utf8",
);

const requiredMainFragments = [
  "adh grant --repair [--json] [--dry-run]",
  "args.contains(\"--repair\")",
  "repairPermissionState(dryRun: dryRun)",
  "Opening Accessibility settings",
];

const requiredDiagnosticsFragments = [
  "struct PermissionRepairReport",
  "struct TCCResetResult",
  "[\"Accessibility\", \"ScreenCapture\"]",
  "/usr/bin/tccutil",
  "\"reset\"",
  "process.terminationStatus == 0",
];

const missing = [
  ...requiredMainFragments.filter((fragment) => !main.includes(fragment)),
  ...requiredDiagnosticsFragments.filter((fragment) => !diagnostics.includes(fragment)),
];

if (missing.length) {
  console.error("Missing expected macOS grant repair fragments:");
  for (const fragment of missing) console.error(`- ${fragment}`);
  process.exit(1);
}

console.log("macOS grant repair static checks ok");
