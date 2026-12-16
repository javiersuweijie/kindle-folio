// The publisher runs on the maintainer's machine or in an approved Actions
// environment. The download Worker has no publisher credentials or write route.
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { buildNumber, publicKeyFromTrust, verifyRelease } from "./release.mjs";

function check(ok, message) {
  if (!ok) throw new Error(message);
}

export async function publish(request, record, engines, key) {
  verifyRelease(record, engines, key);
  const { build, version, channel } = record;
  const pointer = "channels/" + channel + ".json";
  const before = await request(pointer);
  check(before.ok || before.status === 404, "Unable to read current release");
  const body = JSON.stringify(record);
  if (before.ok) {
    const prior = await before.text();
    if (prior === body) return;
    const old = JSON.parse(prior);
    check(
      old.channel === channel && old.build < build && before.headers.has("etag"),
      "Refusing to replace or downgrade a published release",
    );
  }
  async function put(path, data, precondition) {
    const response = await request(path, {
      method: "PUT",
      body: data,
      headers: {
        ...precondition,
        "Content-Type": path.endsWith(".json") ? "application/json" : "application/octet-stream",
      },
    });
    if (response.status === 412 && path !== pointer) {
      // Retrying after a failed upload is safe only for byte-identical content.
      const existing = await request(path);
      if (existing.ok && Buffer.from(await existing.arrayBuffer()).equals(Buffer.from(data))) return;
    }
    check(
      response.ok,
      "Upload failed for " + path + " (" + response.status + "). Recheck the release before retrying.",
    );
  }
  const create = { "If-None-Match": "*" };
  for (const platform of ["kindle", "macos"])
    await put("engines/" + platform + "/" + version, engines[platform], create);
  await put("catalog/" + version + ".json", body, create);
  // Move the channel only after both immutable artifacts and their catalog entry exist.
  await put(pointer, body, before.ok ? { "If-Match": before.headers.get("etag") } : create);
}
// Accept the original pack directory or an extracted GitHub bridge archive.
export function loadRelease(folder) {
  const read = (path) => readFileSync(join(folder, path));
  if (existsSync(join(folder, "release.json"))) {
    return {
      record: JSON.parse(read("release.json")),
      engines: { kindle: read("kindle"), macos: read("macos") },
    };
  }
  const files = readdirSync(join(folder, "channels")).filter((f) => /^(stable|beta)\.json$/.test(f));
  check(files.length === 1, "Extract exactly one bridge archive to a new directory");
  const body = read("channels/" + files[0]);
  const record = JSON.parse(body);
  buildNumber(record.version);
  check(
    record.channel + ".json" === files[0] && body.equals(read("catalog/" + record.version + ".json")),
    "Bridge catalog and channel disagree",
  );
  const engines = {
    kindle: read("engines/kindle/" + record.version),
    macos: read("engines/macos/" + record.version),
  };
  return { record, engines };
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  const args = process.argv.slice(2);
  const verifyOnly = args[0] === "--verify";
  if (verifyOnly) args.shift();
  check(args.length === 2, "Use publish.mjs [--verify] FOLDER TRUST_JSON");
  const [folder, trust] = args;
  const publicKey = publicKeyFromTrust(JSON.parse(readFileSync(trust)));
  const { record, engines } = loadRelease(folder);
  if (verifyOnly) {
    verifyRelease(record, engines, publicKey);
    console.log(
      "Verified both editors for Folio " + record.version + " (" + record.channel + "). No uploads.",
    );
    process.exit(0);
  }
  const { AwsClient } = await import("aws4fetch");
  const {
    R2_ACCOUNT_ID: id,
    R2_ACCESS_KEY_ID: accessKeyId,
    R2_SECRET_ACCESS_KEY: secretAccessKey,
    R2_RELEASE_BUCKET: bucket = "folio-releases",
  } = process.env;
  check(
    /^[a-f0-9]{32}$/.test(id) &&
      accessKeyId &&
      secretAccessKey &&
      /^[a-z0-9][a-z0-9-]{1,61}[a-z0-9]$/.test(bucket) &&
      bucket !== "folio-notes",
    "Set the release-only R2 account, access keys and bucket",
  );
  const client = new AwsClient({ accessKeyId, secretAccessKey, service: "s3", region: "auto" });
  const request = (path, options) =>
    client.fetch("https://" + id + ".r2.cloudflarestorage.com/" + bucket + "/" + path, options);
  await publish(request, record, engines, publicKey);
  console.log("Published Folio " + record.version + " to " + record.channel);
}
