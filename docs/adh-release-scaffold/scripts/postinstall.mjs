import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

if (process.platform !== "darwin") {
  process.exit(0);
}

const sourceApp = path.join(root, "dist", "darwin", process.arch, "ADH.app");
const homeApplications = path.join(os.homedir(), "Applications");
const targetApp = path.join(homeApplications, "ADH.app");

try {
  if (!fs.existsSync(sourceApp)) {
    console.warn(`ADH.app runtime not found in npm package: ${sourceApp}`);
    process.exit(0);
  }

  fs.mkdirSync(homeApplications, { recursive: true });

  if (!fs.existsSync(targetApp)) {
    fs.cpSync(sourceApp, targetApp, { recursive: true });
    console.log(`Installed ADH.app to ${targetApp}`);
  }

  console.log("Run `adh grant` before the first macOS GUI task.");
} catch (error) {
  console.warn(`ADH postinstall could not prepare ADH.app: ${error.message}`);
  console.warn("You can still run `adh grant`; it will repair the app location.");
}

