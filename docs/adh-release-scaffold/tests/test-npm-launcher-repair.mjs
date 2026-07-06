import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const repoRoot = process.cwd();
const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "adh-launcher-repair-"));
const packageRoot = path.join(tempRoot, "pkg");
const homeRoot = path.join(tempRoot, "home");
const fakeSystemApp = path.join(tempRoot, "system", "ADH.app");
const fakeUserApp = path.join(homeRoot, "Applications", "ADH.app");
const arch = process.arch;

fs.mkdirSync(path.join(packageRoot, "bin"), { recursive: true });
fs.cpSync(path.join(repoRoot, "bin", "adh"), path.join(packageRoot, "bin", "adh"));

const packageExe = path.join(packageRoot, "dist", "darwin", arch, "ADH.app", "Contents", "MacOS", "adh");
fs.mkdirSync(path.dirname(packageExe), { recursive: true });
fs.writeFileSync(
  packageExe,
  [
    "#!/usr/bin/env node",
    "import fs from 'node:fs';",
    "fs.writeFileSync(process.env.ADH_TEST_MARKER, JSON.stringify(process.argv.slice(2)));",
    "console.log('{\"ready\":true}');",
  ].join("\n")
);
fs.chmodSync(packageExe, 0o755);

const marker = path.join(tempRoot, "marker.json");
const result = spawnSync(
  process.execPath,
  [path.join(packageRoot, "bin", "adh"), "grant", "--status", "--json"],
  {
    env: {
      ...process.env,
      HOME: homeRoot,
      ADH_TEST_MARKER: marker,
      ADH_SYSTEM_APP_PATH: fakeSystemApp,
      ADH_USER_APP_PATH: fakeUserApp,
    },
    encoding: "utf8",
  }
);

if (result.status !== 0) {
  console.error(result.stdout);
  console.error(result.stderr);
  process.exit(result.status ?? 1);
}

const stableExe = path.join(fakeUserApp, "Contents", "MacOS", "adh");
if (!fs.existsSync(stableExe)) {
  console.error(`Expected launcher to copy ADH.app to stable path: ${fakeUserApp}`);
  process.exit(1);
}

const forwardedArgs = JSON.parse(fs.readFileSync(marker, "utf8"));
if (JSON.stringify(forwardedArgs) !== JSON.stringify(["grant", "--status", "--json"])) {
  console.error(`Unexpected forwarded args: ${JSON.stringify(forwardedArgs)}`);
  process.exit(1);
}

console.log("npm launcher repair behavior ok");

