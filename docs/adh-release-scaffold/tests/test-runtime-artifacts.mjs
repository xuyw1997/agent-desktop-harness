import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const repoRoot = process.cwd();
const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "adh-runtime-artifacts-"));

const artifacts = [
  "dist/darwin/arm64/ADH.app/Contents/MacOS/adh",
  "dist/darwin/x64/ADH.app/Contents/MacOS/adh",
  "dist/windows/x64/adh.exe",
  "dist/windows/arm64/adh.exe",
];

for (const artifact of artifacts) {
  const file = path.join(tempRoot, artifact);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, "fake runtime\n");
}

const pass = spawnSync(
  "node",
  [path.join(repoRoot, "scripts", "release", "check-runtime-artifacts.mjs"), tempRoot],
  { encoding: "utf8" }
);

if (pass.status !== 0) {
  console.error(pass.stdout);
  console.error(pass.stderr);
  process.exit(pass.status ?? 1);
}

fs.rmSync(path.join(tempRoot, artifacts[0]));

const fail = spawnSync(
  "node",
  [path.join(repoRoot, "scripts", "release", "check-runtime-artifacts.mjs"), tempRoot],
  { encoding: "utf8" }
);

if (fail.status === 0 || !fail.stderr.includes(artifacts[0])) {
  console.error("Expected missing runtime artifact check to fail with the missing path.");
  console.error(fail.stdout);
  console.error(fail.stderr);
  process.exit(1);
}

console.log("runtime artifacts gate behavior ok");

