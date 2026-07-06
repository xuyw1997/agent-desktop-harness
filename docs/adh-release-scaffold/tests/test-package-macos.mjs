import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

function have(command) {
  return spawnSync("bash", ["-lc", `command -v ${command}`], { stdio: "ignore" }).status === 0;
}

if (process.platform !== "darwin" || !have("hdiutil") || !have("ditto")) {
  console.log("macOS package behavior skipped: hdiutil/ditto unavailable on this platform");
  process.exit(0);
}

const repoRoot = process.cwd();
const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "adh-package-macos-"));
const appPath = path.join(tempRoot, "ADH.app");
const outDir = path.join(tempRoot, "out");
const exePath = path.join(appPath, "Contents", "MacOS", "adh");
const infoPlist = path.join(appPath, "Contents", "Info.plist");
const version = "7.6.5";

fs.mkdirSync(path.dirname(exePath), { recursive: true });
fs.copyFileSync(path.join(repoRoot, "native", "macos", "Resources", "Info.plist"), infoPlist);
fs.writeFileSync(exePath, "#!/usr/bin/env bash\necho 7.6.5\n");
fs.chmodSync(exePath, 0o755);

const result = spawnSync(
  path.join(repoRoot, "scripts", "release", "package-macos.sh"),
  [version],
  {
    env: {
      ...process.env,
      ADH_MACOS_APP_PATH: appPath,
      ADH_RELEASE_OUT_DIR: outDir,
      ADH_ALLOW_DMG_SKIP: "1",
    },
    encoding: "utf8",
  }
);

if (result.status !== 0) {
  console.error(result.stdout);
  console.error(result.stderr);
  process.exit(result.status ?? 1);
}

const zipPath = path.join(outDir, `ADH-${version}-macos-universal.zip`);
if (!fs.existsSync(zipPath) || fs.statSync(zipPath).size === 0) {
  console.error(`Expected non-empty artifact: ${zipPath}`);
  process.exit(1);
}

const dmgPath = path.join(outDir, `ADH-${version}-macos-universal.dmg`);
if (fs.existsSync(dmgPath) && fs.statSync(dmgPath).size === 0) {
  console.error(`DMG artifact exists but is empty: ${dmgPath}`);
  process.exit(1);
}

console.log("macOS package behavior ok");
