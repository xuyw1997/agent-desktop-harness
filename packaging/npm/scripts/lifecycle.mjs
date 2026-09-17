import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const operation = process.argv[2] ?? "install";
const dataRoot = process.env.ADH_DATA_ROOT ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), "ADH");
const sessions = path.join(dataRoot, "sessions");

function running(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return error?.code === "EPERM";
  }
}

if (fs.existsSync(sessions)) {
  for (const name of fs.readdirSync(sessions)) {
    if (!/^daemon-\d+\.pid$/.test(name)) continue;
    const pid = Number.parseInt(fs.readFileSync(path.join(sessions, name), "utf8").trim(), 10);
    if (Number.isInteger(pid) && running(pid)) {
      console.error(`Cannot ${operation} @xuyuanwu/adh while ADH daemon PID ${pid} is running. Run \`adh stop\` first.`);
      process.exit(1);
    }
  }
}
