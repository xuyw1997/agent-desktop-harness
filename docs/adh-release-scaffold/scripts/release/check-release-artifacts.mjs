import fs from "node:fs";
import path from "node:path";

const outDir = path.resolve(process.argv[2] ?? "dist/release/github");
const version = process.argv[3] ?? readPackageVersion();

function readPackageVersion() {
  const pkgPath = path.resolve("package.json");
  if (!fs.existsSync(pkgPath)) {
    console.error("Version argument is required when package.json is unavailable.");
    process.exit(1);
  }
  return JSON.parse(fs.readFileSync(pkgPath, "utf8")).version;
}

const required = [
  `ADH-${version}-macos-universal.zip`,
  `ADH-${version}-macos-universal.dmg`,
  "checksums.txt",
  "sbom.spdx.json",
];

const missing = [];
const empty = [];
for (const name of required) {
  const file = path.join(outDir, name);
  if (!fs.existsSync(file)) {
    missing.push(name);
  } else if (fs.statSync(file).size === 0) {
    empty.push(name);
  }
}

if (missing.length || empty.length) {
  if (missing.length) {
    console.error("Missing release artifacts:");
    for (const name of missing) console.error(`- ${name}`);
  }
  if (empty.length) {
    console.error("Empty release artifacts:");
    for (const name of empty) console.error(`- ${name}`);
  }
  process.exit(1);
}

const checksums = fs.readFileSync(path.join(outDir, "checksums.txt"), "utf8");
for (const name of required.filter((name) => name !== "checksums.txt" && name !== "sbom.spdx.json")) {
  if (!checksums.includes(name)) {
    console.error(`checksums.txt does not include ${name}`);
    process.exit(1);
  }
}

const sbom = JSON.parse(fs.readFileSync(path.join(outDir, "sbom.spdx.json"), "utf8"));
const sbomNames = new Set((sbom.packages ?? []).map((pkg) => pkg.name));
for (const name of required.filter((name) => name.endsWith(".zip") || name.endsWith(".dmg"))) {
  if (!sbomNames.has(name)) {
    console.error(`sbom.spdx.json does not include ${name}`);
    process.exit(1);
  }
}

console.log(`Release artifacts ok for version ${version}.`);

