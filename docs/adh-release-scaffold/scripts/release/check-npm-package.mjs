import fs from "node:fs";
import path from "node:path";

const root = path.resolve(process.argv[2] ?? ".");
const packageJsonPath = path.join(root, "package.json");

function fail(message) {
  console.error(message);
  process.exit(1);
}

if (!fs.existsSync(packageJsonPath)) {
  fail(`package.json not found: ${packageJsonPath}`);
}

const pkg = JSON.parse(fs.readFileSync(packageJsonPath, "utf8"));

if (!pkg.bin?.adh) {
  fail("package.json must expose bin.adh");
}

const binPath = path.join(root, pkg.bin.adh);
if (!fs.existsSync(binPath)) {
  fail(`bin.adh target does not exist: ${binPath}`);
}

if (pkg.optionalDependencies) {
  fail("First release should not use optionalDependencies for platform runtimes.");
}

if (!pkg.scripts?.postinstall) {
  fail("package.json must include a postinstall script for macOS app preparation.");
}

console.log(`ADH npm package metadata ok: ${pkg.name}@${pkg.version}`);

