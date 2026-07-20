#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

if (process.platform !== "win32" || process.arch !== "x64") {
  console.error(`ADH Windows alpha supports win32/x64, got ${process.platform}/${process.arch}`);
  process.exit(1);
}

const packageRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const payloadRoot = path.join(packageRoot, "dist", "windows", "x64");
const executable = path.join(payloadRoot, "adh.exe");
if (!fs.existsSync(executable)) {
  console.error(`ADH canonical payload is missing: ${executable}`);
  process.exit(1);
}

const result = spawnSync(executable, process.argv.slice(2), {
  cwd: process.cwd(),
  env: {
    ...process.env,
    ADH_INSTALL_CHANNEL: "windows_npm",
    ADH_INSTALL_ROOT: payloadRoot,
  },
  stdio: "inherit",
  windowsHide: true,
});
if (result.error) {
  console.error(result.error.message);
  process.exit(1);
}
process.exit(result.status ?? 1);
