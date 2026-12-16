// The publisher runs on the maintainer's machine or in an approved Actions
// environment. The download Worker has no publisher credentials or write route.
import { AwsClient } from "aws4fetch";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { createHash, createPublicKey, verify } from "node:crypto";
import { buildNumber } from "./release.mjs";

function check(ok, message) {
  if (!ok) throw new Error(message);
}

export async function publish(request, record, engines, key) {
  const { build, version, channel, targets } = record;
  check(
    buildNumber(version) === build && channel === (version.includes("-") ? "beta" : "stable"),
    "Invalid release",
  );
  for (const platform of ["kindle", "macos"]) {
    const { payload, signature } = targets[platform];
    check(
      verify(null, Buffer.from(payload), key, Buffer.from(signature, "base64")),
      "Bad release signature",
    );
    const data = JSON.parse(payload);
    const digest = createHash("sha256").update(engines[platform]).digest("hex");
    check(
      data.platform === platform &&
        data.version === version &&
        data.channel === channel &&
        data.build === build &&
        data.size === engines[platform].length &&
        data.sha256 === digest,
      "Engine mismatch",
    );
  }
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
if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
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
  const [folder, trust] = process.argv.slice(2);
  const publicBytes = Buffer.from(JSON.parse(readFileSync(trust)).publicKey, "base64");
  const publicKey = createPublicKey({
    key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), publicBytes]),
    format: "der",
    type: "spki",
  });
  const client = new AwsClient({ accessKeyId, secretAccessKey, service: "s3", region: "auto" });
  const request = (path, options) =>
    client.fetch("https://" + id + ".r2.cloudflarestorage.com/" + bucket + "/" + path, options);
  const record = JSON.parse(readFileSync(join(folder, "release.json")));
  await publish(
    request,
    record,
    { kindle: readFileSync(join(folder, "kindle")), macos: readFileSync(join(folder, "macos")) },
    publicKey,
  );
  console.log("Published Folio " + record.version + " to " + record.channel);
}
