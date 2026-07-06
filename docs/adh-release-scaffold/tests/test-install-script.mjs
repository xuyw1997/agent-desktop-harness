import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const repoRoot = process.cwd();
const installScript = path.join(repoRoot, "scripts", "install", "install.sh");

function makeTempBin() {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "adh-install-test-"));
  const bin = path.join(root, "bin");
  fs.mkdirSync(bin, { recursive: true });
  return { root, bin, log: path.join(root, "calls.log") };
}

function writeExecutable(file, body) {
  fs.writeFileSync(file, body);
  fs.chmodSync(file, 0o755);
}

function runInstall(env) {
  return spawnSync("bash", [installScript], {
    env: {
      ...process.env,
      ...env,
    },
    encoding: "utf8",
  });
}

{
  const t = makeTempBin();
  writeExecutable(
    path.join(t.bin, "brew"),
    `#!/usr/bin/env bash\necho "brew $*" >> "${t.log}"\nexit 0\n`
  );
  writeExecutable(
    path.join(t.bin, "npm"),
    `#!/usr/bin/env bash\necho "npm $*" >> "${t.log}"\nexit 0\n`
  );

  const result = runInstall({ PATH: `${t.bin}:${process.env.PATH}` });
  if (result.status !== 0) {
    console.error(result.stdout);
    console.error(result.stderr);
    process.exit(result.status ?? 1);
  }
  const calls = fs.readFileSync(t.log, "utf8").trim().split("\n");
  if (calls[0] !== "brew install --cask adh-dev/tap/adh" || calls.length !== 1) {
    console.error(`Expected brew-only install path, got: ${JSON.stringify(calls)}`);
    process.exit(1);
  }
}

{
  const t = makeTempBin();
  writeExecutable(
    path.join(t.bin, "brew"),
    `#!/usr/bin/env bash\necho "brew $*" >> "${t.log}"\nexit 7\n`
  );
  writeExecutable(
    path.join(t.bin, "npm"),
    `#!/usr/bin/env bash\necho "npm $*" >> "${t.log}"\nexit 0\n`
  );

  const result = runInstall({ PATH: `${t.bin}:${process.env.PATH}` });
  if (result.status !== 0) {
    console.error(result.stdout);
    console.error(result.stderr);
    process.exit(result.status ?? 1);
  }
  const calls = fs.readFileSync(t.log, "utf8").trim().split("\n");
  const expected = [
    "brew install --cask adh-dev/tap/adh",
    "npm install -g @adhq/adh",
  ];
  if (JSON.stringify(calls) !== JSON.stringify(expected)) {
    console.error(`Expected brew fallback to npm, got: ${JSON.stringify(calls)}`);
    process.exit(1);
  }
}

console.log("install script behavior ok");

