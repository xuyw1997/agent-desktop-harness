import fs from "node:fs";

const text = fs.readFileSync("docs/macos-tcc-repair-runbook.md", "utf8");
const required = [
  "adh grant --repair",
  "must not",
  "silently reset TCC",
  "dev.adh.agent",
  "dev.adh.agent.dev",
  "Terminal.app",
  "node",
  "AXIsProcessTrustedWithOptions",
  "CGPreflightScreenCaptureAccess",
  "tccutil reset Accessibility dev.adh.agent",
  "tccutil reset ScreenCapture dev.adh.agent",
  "Accessibility functional probe",
  "screenshot functional probe",
  "adh doctor --json",
  "adh grant --status --json",
];

const missing = required.filter((fragment) => !text.includes(fragment));
if (missing.length) {
  console.error("Repair runbook is missing required guidance:");
  for (const fragment of missing) console.error(`- ${fragment}`);
  process.exit(1);
}

console.log("repair runbook coverage ok");
