import fs from "node:fs";
import path from "node:path";

const launcher = path.resolve("bin/adh");
const source = fs.readFileSync(launcher, "utf8");

const requiredFragments = [
  "/Applications",
  "Applications",
  "ADH.app",
  "ensureStableMacOSAppForGrant",
  "fs.cpSync(packageApp, stableApp",
  "ADH_SYSTEM_APP_PATH",
  "ADH_USER_APP_PATH",
  "process.argv[2] !== \"grant\"",
];

const missing = requiredFragments.filter((fragment) => !source.includes(fragment));
if (missing.length) {
  console.error("Launcher is missing expected macOS repair fragments:");
  for (const fragment of missing) console.error(`- ${fragment}`);
  process.exit(1);
}

console.log("launcher static checks ok");
