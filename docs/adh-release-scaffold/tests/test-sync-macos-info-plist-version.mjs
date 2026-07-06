import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const repoRoot = process.cwd();
const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "adh-plist-version-"));
const infoPath = path.join(tempRoot, "Info.plist");

fs.copyFileSync(path.join(repoRoot, "native", "macos", "Resources", "Info.plist"), infoPath);

const syncScript = path.join(repoRoot, "scripts", "release", "sync-macos-info-plist-version.sh");
const sync = spawnSync(syncScript, [infoPath, "9.8.7"], { encoding: "utf8" });
if (sync.status !== 0) {
  console.error(sync.stdout);
  console.error(sync.stderr);
  process.exit(sync.status ?? 1);
}

function readPlist(key) {
  const result = spawnSync("/usr/libexec/PlistBuddy", ["-c", `Print :${key}`, infoPath], {
    encoding: "utf8",
  });
  if (result.status !== 0) {
    console.error(result.stdout);
    console.error(result.stderr);
    process.exit(result.status ?? 1);
  }
  return result.stdout.trim();
}

if (readPlist("CFBundleShortVersionString") !== "9.8.7") {
  console.error("CFBundleShortVersionString was not synced.");
  process.exit(1);
}

if (readPlist("CFBundleVersion") !== "9.8.7") {
  console.error("CFBundleVersion was not synced.");
  process.exit(1);
}

const bad = spawnSync(syncScript, [infoPath, "bad-version"], { encoding: "utf8" });
if (bad.status === 0 || !bad.stderr.includes("Invalid version")) {
  console.error("Expected invalid version to fail.");
  console.error(bad.stdout);
  console.error(bad.stderr);
  process.exit(1);
}

console.log("macOS Info.plist version sync behavior ok");
