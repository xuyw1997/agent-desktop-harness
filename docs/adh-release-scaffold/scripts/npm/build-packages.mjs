import fs from "node:fs";
import path from "node:path";

const repoRoot = process.cwd();
const outDir = parseOutDir(process.argv) ?? path.join(repoRoot, "dist", "npm-staging");
const packageRoot = path.join(outDir, "adh");

function parseOutDir(argv) {
  const index = argv.indexOf("--out-dir");
  return index >= 0 ? path.resolve(argv[index + 1]) : null;
}

function copyRecursive(src, dest) {
  if (!fs.existsSync(src)) return;
  fs.cpSync(src, dest, { recursive: true, force: true });
}

fs.rmSync(packageRoot, { recursive: true, force: true });
fs.mkdirSync(packageRoot, { recursive: true });

for (const entry of ["package.json", "README.md", "bin", "scripts", "dist"]) {
  copyRecursive(path.join(repoRoot, entry), path.join(packageRoot, entry));
}

const pkgPath = path.join(packageRoot, "package.json");
if (!fs.existsSync(pkgPath)) {
  throw new Error(`package.json not found after staging: ${pkgPath}`);
}

const pkg = JSON.parse(fs.readFileSync(pkgPath, "utf8"));
delete pkg.devDependencies;
delete pkg.private;
fs.writeFileSync(pkgPath, `${JSON.stringify(pkg, null, 2)}\n`);

console.log(`Staged npm package: ${packageRoot}`);

