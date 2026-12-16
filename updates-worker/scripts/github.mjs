// Prepare a GitHub release locally. No network or Cloudflare credentials.
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { buildNumber, publicKeyFromTrust, verifyRelease, writeBridge } from "./release.mjs";

export function checkTag(version, tags) {
  const build = buildNumber(version);
  for (const tag of tags) {
    if (!/^v\d+\.\d+\.\d+(-beta\.\d+)?$/.test(tag)) continue;
    const prior = tag.slice(1);
    if (prior.includes("-") === version.includes("-") && buildNumber(prior) >= build)
      throw new Error("Refusing to replace or downgrade " + tag);
  }
}

export function prepare(folder, builds, dir, trust, tags) {
  const record = JSON.parse(readFileSync(join(folder, "release.json")));
  const { version } = record;
  checkTag(version, tags);
  const engines = {
    kindle: readFileSync(join(folder, "kindle")),
    macos: readFileSync(join(folder, "macos")),
  };
  verifyRelease(record, engines, publicKeyFromTrust(trust));
  for (const engine of Object.values(engines)) {
    if (!engine.includes(Buffer.from(trust.publicKey)))
      throw new Error("Build both editors with the repository FOLIO_TRUST_JSON public key");
  }
  const assets = resolve(dir);
  mkdirSync(assets);
  const manifest = JSON.stringify(record);
  writeFileSync(join(assets, "manifest.json"), manifest);
  for (const [platform, data] of Object.entries(engines))
    writeFileSync(join(assets, "folio-" + platform), data);

  const zip = (cwd, name, files) =>
    execFileSync("zip", ["-q", "-X", join(assets, name), ...files], { cwd });
  zip(join(builds, "kindle"), "Folio-Kindle-Scribe.zip", ["documents/Folio 2.sh"]);
  copyFileSync(join(builds, "mac/Folio-Mac.zip"), join(assets, "Folio-Mac-M1.zip"));

  // The same signed bytes can be uploaded through the old publisher or R2 dashboard.
  const bridge = join(folder, "bridge");
  const paths = writeBridge(bridge, record, engines);
  zip(bridge, "Folio-R2-Bridge.zip", paths);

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
