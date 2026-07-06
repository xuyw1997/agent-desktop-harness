import { spawnSync } from "node:child_process";
import path from "node:path";

const script = path.resolve("scripts/e2e/macos-permission-onboarding.sh");
const result = spawnSync("bash", [script], {
  env: {
    ...process.env,
    ADH_E2E_DRY_RUN: "1",
    ADH_E2E_CLI: "/tmp/fake adh",
    ADH_E2E_APP: "Preview",
    ADH_E2E_OUT_DIR: "/tmp/adh dry run",
  },
  encoding: "utf8",
});

if (process.platform !== "darwin") {
  if (result.status === 0) {
    console.error("Expected non-macOS dry-run to fail before executing commands.");
    process.exit(1);
  }
  console.log("e2e dry-run behavior skipped on non-macOS");
  process.exit(0);
}

if (result.status !== 0) {
  console.error(result.stdout);
  console.error(result.stderr);
  process.exit(result.status ?? 1);
}

const expected = [
  "DRY-RUN: /tmp/fake\\ adh grant --status --json",
  "DRY-RUN: /tmp/fake\\ adh grant --repair --dry-run --json",
  "DRY-RUN: /tmp/fake\\ adh grant",
  "DRY-RUN: /tmp/fake\\ adh doctor --json",
  "DRY-RUN: /tmp/fake\\ adh screenshot --app Preview --out /tmp/adh\\ dry\\ run/screenshot.png",
  "DRY-RUN: /tmp/fake\\ adh observe --app Preview --format json",
];

for (const line of expected) {
  if (!result.stdout.includes(line)) {
    console.error(`Missing dry-run line: ${line}`);
    console.error(result.stdout);
    process.exit(1);
  }
}

console.log("e2e dry-run behavior ok");
