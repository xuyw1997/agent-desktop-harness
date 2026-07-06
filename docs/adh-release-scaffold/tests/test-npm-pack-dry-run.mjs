import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const repoRoot = process.cwd();
const outDir = fs.mkdtempSync(path.join(os.tmpdir(), "adh-npm-pack-"));

const stage = spawnSync(
  "node",
  ["scripts/npm/build-packages.mjs", "--out-dir", outDir],
  { cwd: repoRoot, encoding: "utf8" }
);

if (stage.status !== 0) {
  console.error(stage.stdout);
  console.error(stage.stderr);
  process.exit(stage.status ?? 1);
}

const packageRoot = path.join(outDir, "adh");
const npmCache = path.join(outDir, "npm-cache");
const pack = spawnSync("npm", ["pack", "--dry-run", "--json"], {
  cwd: packageRoot,
  env: {
    ...process.env,
    npm_config_cache: npmCache,
  },
  encoding: "utf8",
});

if (pack.status !== 0) {
  console.error(pack.stdout);
  console.error(pack.stderr);
  process.exit(pack.status ?? 1);
}

const result = JSON.parse(pack.stdout);
const files = new Set(result[0].files.map((file) => file.path));
const required = [
  "bin/adh",
  "package.json",
  "README.md",
  "scripts/postinstall.mjs",
  "scripts/install/install.sh",
  "scripts/release/check-npm-package.mjs",
  "scripts/release/check-runtime-artifacts.mjs",
];

const missing = required.filter((file) => !files.has(file));
if (missing.length) {
  console.error("npm pack dry-run is missing required files:");
  for (const file of missing) console.error(`- ${file}`);
  process.exit(1);
}

console.log("npm pack dry-run behavior ok");
