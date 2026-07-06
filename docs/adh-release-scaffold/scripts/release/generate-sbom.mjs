import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

const outDir = path.resolve(process.argv[2] ?? "dist/release/github");
const sbomPath = path.join(outDir, "sbom.spdx.json");

if (!fs.existsSync(outDir)) {
  console.error(`Release output directory not found: ${outDir}`);
  process.exit(1);
}

const files = fs.readdirSync(outDir)
  .filter((name) => /\.(dmg|zip|tgz|msi|exe)$/.test(name))
  .sort();

const packages = files.map((name) => {
  const filePath = path.join(outDir, name);
  const data = fs.readFileSync(filePath);
  const sha256 = crypto.createHash("sha256").update(data).digest("hex");
  return {
    SPDXID: `SPDXRef-File-${name.replace(/[^A-Za-z0-9.]+/g, "-")}`,
    name,
    downloadLocation: "NOASSERTION",
    filesAnalyzed: false,
    checksums: [{ algorithm: "SHA256", checksumValue: sha256 }],
  };
});

const sbom = {
  spdxVersion: "SPDX-2.3",
  dataLicense: "CC0-1.0",
  SPDXID: "SPDXRef-DOCUMENT",
  name: "ADH release artifacts",
  documentNamespace: `https://adh.dev/spdx/${Date.now()}`,
  creationInfo: {
    creators: ["Tool: adh-release-scaffold"],
    created: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
  },
  packages,
};

fs.writeFileSync(sbomPath, `${JSON.stringify(sbom, null, 2)}\n`);
console.log(`Wrote ${sbomPath}`);

