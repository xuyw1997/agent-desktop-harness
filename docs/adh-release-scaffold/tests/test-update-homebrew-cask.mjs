import { spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const repoRoot = process.cwd();
const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "adh-cask-update-"));
const artifactDir = path.join(tempRoot, "dist", "release", "github");
const caskPath = path.join(tempRoot, "Casks", "adh.rb");
const version = "9.8.7";
const dmgPath = path.join(artifactDir, `ADH-${version}-macos-universal.dmg`);

fs.mkdirSync(artifactDir, { recursive: true });
fs.mkdirSync(path.dirname(caskPath), { recursive: true });
fs.copyFileSync(path.join(repoRoot, "packaging", "homebrew", "Casks", "adh.rb"), caskPath);
fs.writeFileSync(dmgPath, "fake dmg for cask update\n");

const expectedSha = crypto
  .createHash("sha256")
  .update(fs.readFileSync(dmgPath))
  .digest("hex");

const result = spawnSync(
  path.join(repoRoot, "scripts", "release", "update-homebrew-cask.sh"),
  [version, dmgPath, caskPath],
  { encoding: "utf8" }
);

if (result.status !== 0) {
  console.error(result.stdout);
  console.error(result.stderr);
  process.exit(result.status ?? 1);
}

const updated = fs.readFileSync(caskPath, "utf8");
if (!updated.includes(`version "${version}"`)) {
  console.error(`Cask version was not updated to ${version}`);
  process.exit(1);
}

if (!updated.includes(`sha256 "${expectedSha}"`)) {
  console.error(`Cask sha256 was not updated to ${expectedSha}`);
  process.exit(1);
}

console.log("homebrew cask update behavior ok");

