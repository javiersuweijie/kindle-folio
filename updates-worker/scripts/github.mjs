// Prepare a GitHub release locally. No network or Cloudflare credentials.
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { buildNumber, publicKeyFromTrust, verifyRelease } from "./release.mjs";

export function checkTag(version, tags) {
  const build = buildNumber(version);
  for (const tag of tags) {
    if (!/^v\d+\.\d+\.\d+(-beta\.\d+)?$/.test(tag)) continue;
    const prior = tag.slice(1);
    if (prior.includes("-") === version.includes("-") && buildNumber(prior) >= build)
      throw new Error("Refusing to replace or downgrade " + tag);
  }
}

// Derive the public summary from the same short lines shown on the device.
// Keep this Markdown outside dist so it never becomes another download.
function releaseNotes(record) {
  const { changes } = JSON.parse(record.targets.kindle.payload);
  const repo = "https://github.com/javiersuweijie/kindle-folio";
  const tag = "v" + record.version;
  const download = repo + "/releases/download/" + tag;
  return [
    "## What's new",
    "",
    ...changes.map((line) => "- " + line),
    "",
    `[Full changelog](${repo}/blob/${tag}/CHANGELOG.md)`,
    "",
    "## Install Folio",
    "",
    `- **Kindle Scribe (1st generation)** — [Download the installer](${download}/Folio-Kindle-Scribe.zip). Extract the ZIP and copy \`Folio 2.sh\` into \`documents/\` over USB. Requires Library scriptlet support.`,
    `- **Apple Silicon Mac** — [Download the app](${download}/Folio-Mac-M1.zip). Extract the ZIP and move \`Folio.app\` to Applications.`,
    "",
    ...(record.targets["windows-x64"] ? [
      `- **Windows x64** — [Download Folio for Windows](${download}/Folio-Windows-x64.exe). Save the file in a permanent folder and run it. No installer required.`,
    ] : []),
    "",
    ...(record.targets["kindle-runtime"] ? [
      "**Upgrading from a pre-0.12 Kindle launcher?** Replace Folio 2.sh via USB once to enable signed launcher updates. Keep your folio data folder. Older launchers still receive editor updates.",
      "",
    ] : []),
    "**In-app updates** — Open **Settings → Sync & services → Software updates**. Leave the raw binaries and manifest to the updater.",
    "",
    `[Installation and recovery guide](${repo}/blob/${tag}/docs/INSTALL.md)`,
    "",
  ].join("\n");
}

export function prepare(folder, builds, dir, trust, tags) {
  const record = JSON.parse(readFileSync(join(folder, "release.json")));
  const { version } = record;
  checkTag(version, tags);
  const engines = {
    kindle: readFileSync(join(folder, "kindle")),
    macos: readFileSync(join(folder, "macos")),
  };
  if (record.targets["windows-x64"]) engines["windows-x64"] = readFileSync(join(folder, "windows-x64"));
  verifyRelease(record, engines, publicKeyFromTrust(trust));
  for (const engine of Object.values(engines)) {
    if (!engine.includes(Buffer.from(trust.publicKey)))
      throw new Error("Build all editors with the repository FOLIO_TRUST_JSON public key");
  }
  writeFileSync(join(folder, "notes.md"), releaseNotes(record));
  const assets = resolve(dir);
  mkdirSync(assets);
  const manifest = JSON.stringify(record);
  writeFileSync(join(assets, "manifest.json"), manifest);
  for (const [platform, data] of Object.entries(engines))
    writeFileSync(join(assets, platform === "windows-x64" ? "Folio-Windows-x64.exe" : "folio-" + platform), data);

  const zip = (cwd, name, files) =>
    execFileSync("zip", ["-q", "-X", join(assets, name), ...files], { cwd });
  zip(join(builds, "kindle"), "Folio-Kindle-Scribe.zip", ["documents/Folio 2.sh"]);
  copyFileSync(join(builds, "mac/Folio-Mac.zip"), join(assets, "Folio-Mac-M1.zip"));

  const hashes = readdirSync(assets)
    .sort()
    .map((file) => {
      const hash = createHash("sha256")
        .update(readFileSync(join(assets, file)))
        .digest("hex");
      return hash + "  " + file + "\n";
    });
  writeFileSync(join(assets, "SHA256.txt"), hashes.join(""));
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  const tags = readFileSync(0, "utf8").trim().split(/\s+/);
  prepare("release-out", "builds", "dist", JSON.parse(process.env.FOLIO_TRUST_JSON), tags);
}
