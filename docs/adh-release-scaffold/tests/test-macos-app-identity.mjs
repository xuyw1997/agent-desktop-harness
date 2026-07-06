import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const repoRoot = process.cwd();
const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "adh-app-identity-"));
const appPath = path.join(tempRoot, "ADH.app");
const infoPath = path.join(appPath, "Contents", "Info.plist");
const exePath = path.join(appPath, "Contents", "MacOS", "adh");

fs.mkdirSync(path.dirname(exePath), { recursive: true });
fs.copyFileSync(path.join(repoRoot, "native", "macos", "Resources", "Info.plist"), infoPath);
fs.writeFileSync(exePath, "#!/usr/bin/env bash\necho 0.1.0\n");
fs.chmodSync(exePath, 0o755);

const checker = path.join(repoRoot, "scripts", "release", "check-macos-app-identity.sh");
const pass = spawnSync(checker, [appPath], { encoding: "utf8" });
if (pass.status !== 0) {
  console.error(pass.stdout);
  console.error(pass.stderr);
  process.exit(pass.status ?? 1);
}

const wrongVersion = spawnSync(checker, [appPath], {
  encoding: "utf8",
  env: { ...process.env, ADH_EXPECTED_VERSION: "9.9.9" },
});
if (wrongVersion.status === 0 || !wrongVersion.stderr.includes("Bundle version mismatch")) {
  console.error("Expected bundle version mismatch to fail.");
  console.error(wrongVersion.stdout);
  console.error(wrongVersion.stderr);
  process.exit(1);
}

const badInfo = fs.readFileSync(infoPath, "utf8").replace("dev.adh.agent", "dev.adh.changed");
fs.writeFileSync(infoPath, badInfo);

const fail = spawnSync(checker, [appPath], { encoding: "utf8" });
if (fail.status === 0 || !fail.stderr.includes("Bundle id mismatch")) {
  console.error("Expected bundle id mismatch to fail.");
  console.error(fail.stdout);
  console.error(fail.stderr);
  process.exit(1);
}

console.log("macOS app identity gate behavior ok");
