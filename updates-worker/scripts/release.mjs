import {
  createHash,
  createPrivateKey,
  createPublicKey,
  generateKeyPairSync,
  sign,
  verify,
} from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

function check(ok, message) {
  if (!ok) throw new Error(message);
}

export function buildNumber(version) {
  check(typeof version === "string", "Invalid version");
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
    minimumLauncher: platform === "kindle-runtime" ? 2 : 1,
    ...(platform === "kindle-runtime" ? { runtimeProtocol: 1 } : {}),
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

export function publicKeyFromTrust(trust) {
  const bytes = Buffer.from(trust.publicKey, "base64");
  check(bytes.length === 32 && bytes.toString("base64") === trust.publicKey, "Invalid public key");
  return createPublicKey({
    key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), bytes]),
    format: "der",
    type: "spki",
  });
}

// One download, two distinct authorizations. Never infer permission to run
// the supervisor from a legacy editor signature.
function hasRuntime(version, kindle) {
  const present = kindle.includes(Buffer.from("folio-kindle-runtime/1"));
  check(present || buildNumber(version) < buildNumber("0.12.0-beta.1"), "Missing Kindle runtime protocol");
  return present;
}

export function verifyRelease(record, engines, key) {
  const { build, version, channel, targets } = record;
  check(
    buildNumber(version) === build && channel === (version.includes("-") ? "beta" : "stable"),
    "Invalid release",
  );
  const platforms = ["kindle", "macos"];
  if (hasRuntime(version, engines.kindle)) {
    check(targets["kindle-runtime"], "Missing Kindle runtime signature");
    platforms.push("kindle-runtime");
  } else check(!targets["kindle-runtime"], "Unexpected Kindle runtime signature");
  if (targets["windows-x64"] || engines["windows-x64"]) {
    check(targets["windows-x64"] && engines["windows-x64"], "Missing Windows editor or signature");
    platforms.push("windows-x64");
  }
  for (const platform of platforms) {
    const { payload, signature } = targets[platform];
    check(
      verify(null, Buffer.from(payload), key, Buffer.from(signature, "base64")),
      "Bad release signature",
    );
    const data = JSON.parse(payload);
    const runtime = platform === "kindle-runtime";
    const engine = engines[runtime ? "kindle" : platform];
    const digest = createHash("sha256").update(engine).digest("hex");
    check(
      data.platform === platform &&
        data.version === version &&
        data.channel === channel &&
        data.build === build &&
        data.minimumLauncher === (runtime ? 2 : 1) &&
        data.runtimeProtocol === (runtime ? 1 : undefined) &&
        data.dataSchema === 1 && data.minimumSyncProtocol === 1 && data.rollbackCompatible === true &&
        data.size === engine.length &&
        data.sha256 === digest,
      "Engine mismatch",
    );
  }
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

function windowsX64(data) {
  const pe = data.readUInt32LE(60);
  return data.readUInt16LE(0) === 0x5a4d && pe >= 64 && pe + 26 <= data.length &&
    data.readUInt32LE(pe) === 0x4550 && data.readUInt16LE(pe + 4) === 0x8664 &&
    (data.readUInt16LE(pe + 22) & 0x2002) === 2 && data.readUInt16LE(pe + 24) === 0x20b;
}

function signedEditors(version, kindle, macos, notes, key, windows) {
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
  const engines = {};
  // Legacy Worker migrations still only accept Kindle and Mac.
  const paths = { kindle, macos };
  if (windows) paths["windows-x64"] = windows;
  for (const [platform, path] of Object.entries(paths)) {
    const data = readFileSync(path);
    check(data.length > 8192 && data.length <= 48 * 1024 * 1024, "Check engine size");
    const arm = data.subarray(0, 6).toString("hex") === "7f454c460101" && data.readUInt16LE(18) === 40;
    const apple = data.subarray(0, 8).toString("hex") === "cffaedfe0c000001";
    check(platform === "kindle" ? arm : platform === "macos" ? apple : windowsX64(data), "Wrong engine architecture for " + platform);
    check(
      data.includes(Buffer.from("folio-engine/" + version + "/schema1")),
      "Engine version does not match tag",
    );
    record.targets[platform] = envelope(key, platform, version, data, changes);
    if (platform === "kindle" && hasRuntime(version, data)) {
      record.targets["kindle-runtime"] = envelope(key, "kindle-runtime", version, data, changes);
    }
    engines[platform] = data;
  }
  return { record, engines };
}

function pack(version, kindle, macos, notes, dir, windows) {
  check(
    process.env.FOLIO_SIGNING_KEY || process.env.FOLIO_KEY_FILE,
    "Set FOLIO_SIGNING_KEY or FOLIO_KEY_FILE",
  );
  const key = createPrivateKey(
    process.env.FOLIO_SIGNING_KEY || readFileSync(process.env.FOLIO_KEY_FILE),
  );
  const { record, engines } = signedEditors(version, kindle, macos, notes, key, windows);
  mkdirSync(dir, { recursive: true });
  for (const [platform, data] of Object.entries(engines)) writeFileSync(join(dir, platform), data);
  writeFileSync(join(dir, "release.json"), JSON.stringify(record));
}

export function writeBridge(bridge, record, engines) {
  mkdirSync(bridge);
  const { version, channel } = record;
  const manifest = JSON.stringify(record);
  const objects = {
    ["engines/kindle/" + version]: engines.kindle,
    ["engines/macos/" + version]: engines.macos,
    ["catalog/" + version + ".json"]: manifest,
    ["channels/" + channel + ".json"]: manifest,
  };
  for (const [name, data] of Object.entries(objects)) {
    mkdirSync(dirname(join(bridge, name)), { recursive: true });
    writeFileSync(join(bridge, name), data);
  }
  return Object.keys(objects);
}

// Offline option for owners of the original release key. Never copy the key
// into the upload directory or require R2 credentials to prepare an archive.
function bridge(version, keys) {
  const key = createPrivateKey(readFileSync(join(keys, "signing.pem")));
  const trust = JSON.parse(readFileSync(join(keys, "trust.json")));
  const { record, engines } = signedEditors(
    version,
    "engines/kindle",
    "engines/macos",
    "changes.txt",
    key,
  );
  verifyRelease(record, engines, publicKeyFromTrust(trust));
  writeBridge("r2-upload", record, engines);
  console.log("Verified Folio " + version + ". Upload the contents of r2-upload, channels last.");
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  const [op, ...args] = process.argv.slice(2);
  if (op === "init" && args.length === 2) init(...args);
  else if (op === "bridge" && args.length === 2) bridge(...args);
  else if (op === "pack" && [5, 6].includes(args.length)) pack(...args);
  else
    throw new Error(
      "Use init HTTPS_ORIGIN NEW_DIRECTORY, bridge VERSION KEY_DIRECTORY, or pack VERSION KINDLE_ENGINE MAC_ENGINE NOTES OUTPUT [WINDOWS_EXE]",
    );
}
