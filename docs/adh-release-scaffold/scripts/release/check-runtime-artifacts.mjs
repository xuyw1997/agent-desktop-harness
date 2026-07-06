import fs from "node:fs";
import path from "node:path";

const root = path.resolve(process.argv[2] ?? ".");

const required = [
  "dist/darwin/arm64/ADH.app/Contents/MacOS/adh",
  "dist/darwin/x64/ADH.app/Contents/MacOS/adh",
  "dist/windows/x64/adh.exe",
  "dist/windows/arm64/adh.exe",
];

const missing = required.filter((file) => !fs.existsSync(path.join(root, file)));

if (missing.length) {
  console.error("Missing runtime artifacts:");
  for (const file of missing) console.error(`- ${file}`);
  process.exit(1);
}

console.log(`Runtime artifacts ok: ${required.length} required artifacts present.`);
