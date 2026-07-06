import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const repoRoot = process.cwd();
const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "adh-release-artifacts-"));
const version = "4.3.2";
const zipName = `ADH-${version}-macos-universal.zip`;
const dmgName = `ADH-${version}-macos-universal.dmg`;

fs.writeFileSync(path.join(tempRoot, zipName), "fake zip\n");
fs.writeFileSync(path.join(tempRoot, dmgName), "fake dmg\n");

const checksums = spawnSync(
  path.join(repoRoot, "scripts", "release", "generate-checksums.sh"),
  [tempRoot],
  { encoding: "utf8" }
);
if (checksums.status !== 0) {
  console.error(checksums.stdout);
  console.error(checksums.stderr);
  process.exit(checksums.status ?? 1);
}

const sbom = spawnSync(
  "node",
  [path.join(repoRoot, "scripts", "release", "generate-sbom.mjs"), tempRoot],
  { encoding: "utf8" }
);
if (sbom.status !== 0) {
  console.error(sbom.stdout);
  console.error(sbom.stderr);
  process.exit(sbom.status ?? 1);
}

const checker = path.join(repoRoot, "scripts", "release", "check-release-artifacts.mjs");
const pass = spawnSync("node", [checker, tempRoot, version], { encoding: "utf8" });
if (pass.status !== 0) {
  console.error(pass.stdout);
  console.error(pass.stderr);
  process.exit(pass.status ?? 1);
}

fs.rmSync(path.join(tempRoot, dmgName));
const fail = spawnSync("node", [checker, tempRoot, version], { encoding: "utf8" });
if (fail.status === 0 || !fail.stderr.includes(dmgName)) {
  console.error("Expected missing DMG to fail release artifact check.");
  console.error(fail.stdout);
  console.error(fail.stderr);
  process.exit(1);
}

console.log("release artifacts gate behavior ok");

