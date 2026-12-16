import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

function check(ok, message) {
  if (!ok) throw new Error(message);
}

export function buildNumber(version) {
  const m = /^(0|[1-9]\d{0,2})\.(0|[1-9]\d{0,2})\.(0|[1-9]\d{0,2})(?:-beta\.([1-9]\d{0,2}))?$/.exec(
    version,
  );
  check(m, "Use x.y.z or x.y.z-beta.N with components under 1000.");
  return ((Number(m[1]) * 1000 + Number(m[2])) * 1000 + Number(m[3])) * 1000 + Number(m[4] ?? 1000);
}

export function envelope(privateKey, platform, version, data, changes) {
  const details = {
    version,
    build: buildNumber(version),
    channel: version.includes("-") ? "beta" : "stable",
    platform,
    minimumLauncher: 1,
    minimumSyncProtocol: 1,
    dataSchema: 1,
    rollbackCompatible: true,
    sha256: createHash("sha256").update(data).digest("hex"),
    size: data.length,
    changes,
  };
  const payload = JSON.stringify(details);
  return { payload, signature: sign(null, Buffer.from(payload), privateKey).toString("base64") };
}

function init(origin, dir) {
  const url = new URL(origin);
  check(
    url.protocol === "https:" && url.origin === origin,
    "Supply the exact HTTPS origin without a trailing slash.",
  );
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  mkdirSync(dir, { mode: 0o700 });
  writeFileSync(join(dir, "signing.pem"), privateKey.export({ type: "pkcs8", format: "pem" }), {
    mode: 0o600,
    flag: "wx",
  });
  const publicBytes = publicKey.export({ format: "der", type: "spki" }).subarray(-32);
  writeFileSync(
    join(dir, "trust.json"),
    JSON.stringify({ origin, publicKey: publicBytes.toString("base64") }) + "\n",
  );
  console.log("Keep signing.pem private. Copy only trust.json to each device's updates folder.");
}

function pack(version, kindle, macos, notes, dir) {
  const key = createPrivateKey(
    process.env.FOLIO_SIGNING_KEY || readFileSync(process.env.FOLIO_KEY_FILE),
  );
  check(createPublicKey(key).asymmetricKeyType === "ed25519", "Expected Ed25519 key");
  const changes = readFileSync(notes, "utf8").trim().split(/\r?\n/).filter(Boolean);
  check(
    changes.length > 0 &&
      changes.length <= 5 &&
      changes.every((t) => Buffer.byteLength(t) <= 120 && !/[\x00-\x1f]/.test(t)),
    "Write one to five short release notes (120 bytes each).",
  );
  const record = {
    version,
    build: buildNumber(version),
    channel: version.includes("-") ? "beta" : "stable",
    targets: {},
  };
  mkdirSync(dir, { recursive: true });
  for (const [platform, path] of Object.entries({ kindle, macos })) {
    const data = readFileSync(path);
    check(data.length > 8192 && data.length <= 48 * 1024 * 1024, "Check engine size");
    const arm = data.subarray(0, 6).toString("hex") === "7f454c460101" && data.readUInt16LE(18) === 40;
    const apple = data.subarray(0, 8).toString("hex") === "cffaedfe0c000001";
    check(platform === "kindle" ? arm : apple, "Wrong engine architecture for " + platform);
    check(
      data.includes(Buffer.from("folio-engine/" + version + "/schema1")),
      "Engine version does not match tag",
    );
    record.targets[platform] = envelope(key, platform, version, data, changes);
    writeFileSync(join(dir, platform), data);
  }
  writeFileSync(join(dir, "release.json"), JSON.stringify(record));
}
if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  const [op, ...args] = process.argv.slice(2);
  if (op === "init" && args.length === 2) init(...args);
  else if (op === "pack" && args.length === 5) pack(...args);
  else
    throw new Error(
      "Use init HTTPS_ORIGIN NEW_DIRECTORY or pack VERSION KINDLE_ENGINE MAC_ENGINE NOTES OUTPUT",
    );
}
