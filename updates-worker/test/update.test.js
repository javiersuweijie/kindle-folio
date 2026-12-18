import assert from "node:assert/strict";
import { before, after, test } from "node:test";
import { Miniflare } from "miniflare";
import { generateKeyPairSync, sign, verify } from "node:crypto";
import { mkdtemp, mkdir, readFile, writeFile, rm, stat, access } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { githubFixture } from "./github-fixture.js";
import { envelope, buildNumber } from "../scripts/release.mjs";

const pair = generateKeyPairSync("ed25519");
const bin = process.env.FOLIO_BIN && resolve(process.env.FOLIO_BIN);
const execute = promisify(execFile);
const fixture = Buffer.from("signed fixture");
const summary = [
  "Faster page turns",
  "Improved handwriting and text selection",
  "Recover the last working editor",
];
let mf, base, bucket;
before(async () => {
  mf = new Miniflare({
    modules: true,
    scriptPath: "src/index.js",
    compatibilityDate: "2026-06-01",
    r2Buckets: ["RELEASES"],
    host: "127.0.0.1",
    port: 0,
  });
  base = (await mf.ready).origin;
  bucket = await mf.getR2Bucket("RELEASES");
});
after(async () => mf.dispose());

function release(version, data) {
  const channel = version.includes("-") ? "beta" : "stable";
  const targets = Object.fromEntries(
    ["kindle", "macos"].map((t) => [t, envelope(pair.privateKey, t, version, data, summary)]),
  );
  return { version, channel, build: buildNumber(version), targets };
}
async function publish(r, data) {
  await bucket.put("catalog/" + r.version + ".json", JSON.stringify(r));
  for (const t of ["kindle", "macos"]) await bucket.put("engines/" + t + "/" + r.version, data);
  await bucket.put("channels/" + r.channel + ".json", JSON.stringify(r));
}
test("channel isolation, signed manifests, history, binaries and read-only endpoints", async () => {
  const r = release("0.11.0", fixture);
  const beta = release("0.12.0-beta.2", fixture);
  await publish(r, fixture);
  await publish(beta, fixture);
  const get = (route, method) => fetch(base + "/v1/" + route, { method });
  for (const platform of ["kindle", "macos"]) {
    for (const row of [r, beta]) {
      const env = await (await get("latest/" + platform + "?channel=" + row.channel)).json();
      assert(
        verify(null, Buffer.from(env.payload), pair.publicKey, Buffer.from(env.signature, "base64")),
      );
      assert.equal(JSON.parse(env.payload).platform, platform);
      assert.equal(JSON.parse(env.payload).version, row.version);
      const url = "download/" + platform + "/" + row.version;
      assert.deepEqual(Buffer.from(await (await get(url)).arrayBuffer()), fixture);
      assert.equal((await get(url, "HEAD")).headers.get("content-length"), String(fixture.length));
      for (const method of ["DELETE", "PUT", "POST"]) assert.equal((await get(url, method)).status, 405);
    }
  }
  assert.deepEqual((await (await get("releases")).json()).versions, [r.version, beta.version]);
  assert.deepEqual(await (await get("releases/" + r.version)).json(), r);
  assert.equal((await get("latest/kindle?channel=untrusted")).status, 400);
  for (const p of [
    "latest/unknown",
    "download/kindle/nope",
    "releases/9.9.9",
    "dav/",
    "download/macos/0.0.0",
  ])
    assert.equal((await get(p)).status, 404);
  assert(buildNumber("1.0.0") > buildNumber("1.0.0-beta.999"));
  assert(buildNumber("1.0.0-beta.1") > buildNumber("0.999.999"));
  assert.throws(() => buildNumber("1.0.1-foo"));
});

const tap = (x, y) =>
  "touch down " + x * 2.5 + " " + y * 2.5 + "\ntouch up " + x * 2.5 + " " + y * 2.5 + "\n";
const settings = "key 15 0\n" + tap(85, 948) + tap(90, 209) + tap(100, 368);
test(
  "native editor verifies updates, runs a trial, requests rollback and protects user data",
  { skip: !bin, timeout: 120000 },
  async () => {
    const root = await mkdtemp(join(tmpdir(), "folio-updates-"));
    const gh = await githubFixture(bucket, base);
    const dir = join(root, "updates");
    const marker = join(root, "force-rollback");
    const env = { ...process.env, FOLIO_ROOT: root };
    const args = (...a) => execute(bin, ["--update", ...a], { env, timeout: 15000 });
    const panel = join(root, "panel");
    const get = async (file) => JSON.parse(await readFile(join(dir, file), "utf8"));
    const state = () => get("active.json");
    const run = (script, live = false) => {
      const job = execute(bin, [], { env: live ? { ...env, FOLIO_PANEL: panel } : env, timeout: 20000 });
      job.child.stdin.end(script + "state\nquit\n");
      return job.then(({ stdout }) => JSON.parse(stdout.trim().split("\n").at(-1)));
    };
    const closeFromUpdates = async (live) => {
      const job = execute(bin, [], { env: live ? { ...env, FOLIO_PANEL: panel } : env, timeout: 20000 });
      // The state after the tap must never be processed.
      job.child.stdin.end(settings + "state\n" + tap(243, 491) + "state\n");
      const { stdout } = await job;
      assert.equal(JSON.parse(stdout.trim()).menu, "updates");
    };
    const shot = (name) =>
      process.env.FOLIO_SHOTS ? "shot " + join(process.env.FOLIO_SHOTS, name + ".png") + "\n" : "";
    try {
      await mkdir(dir);
      await mkdir(join(root, "notes"));
      const note = join(root, "notes", "private.md");
      await writeFile(note, "preserve me");
      await writeFile(panel, Buffer.alloc(1860 * 2480 + 64));
      const raw = pair.publicKey
        .export({ format: "der", type: "spki" })
        .subarray(-32)
        .toString("base64");
      await assert.rejects(args("check"), /trust.json/);
      assert.equal((await run(settings + shot("setup"))).menu, "updates");
      await writeFile(join(dir, "trust.json"), JSON.stringify({ origin: gh.origin, publicKey: raw }));
      const original = await readFile(bin);
      const data = Buffer.concat([original, Buffer.from(" test candidate")]);
      const r = release("900.11.0", data);
      const digest = JSON.parse(r.targets.macos.payload).sha256;
      const download = () => args("download", digest);
      for (const [change, pattern] of [
        [{ platform: "kindle" }, /wrong device/],
        [{ minimumLauncher: 2 }, /Incompatible/],
        [{ dataSchema: 2 }, /Incompatible/],
        [{ rollbackCompatible: false }, /Incompatible/],
        [{ minimumSyncProtocol: 2 }, /Incompatible/],
        [{ channel: "beta" }, /wrong device/],
      ]) {
        const broken = structuredClone(r);
        const payload = JSON.stringify({ ...JSON.parse(r.targets.macos.payload), ...change });
        broken.targets.macos = {
          payload,
          signature: sign(null, Buffer.from(payload), pair.privateKey).toString("base64"),
        };
        await bucket.put("channels/stable.json", JSON.stringify(broken));
        await assert.rejects(args("check"), pattern);
      }
      const tampered = structuredClone(r);
      tampered.targets.macos.payload += " ";
      await bucket.put("channels/stable.json", JSON.stringify(tampered));
      await assert.rejects(args("check"), /signature/);
      await publish(r, data);
      gh.redirect = "https://example.org/manifest.json";
      await assert.rejects(args("check"), /Unexpected release redirect/);
      gh.redirect = gh.prefix + "latest/download/manifest.json";
      await assert.rejects(args("check"), /Too many release redirects/);
      gh.redirect = "";
      await args("check");
      assert(gh.requests.includes(gh.prefix + "latest/download/manifest.json"));
      assert(!gh.requests.some((p) => p.startsWith("/repos/") || p.startsWith("/v1/")));
      await run(settings + shot("available") + tap(544, 498));
      assert.equal((await get("settings.json")).skipped, "900.11.0");
      await assert.rejects(download(), /changed/);
      await run(settings + tap(544, 498) + tap(200, 606) + tap(220, 678));
      assert.equal((await get("settings.json")).beta, true);
      assert.equal((await get("settings.json")).manual, true);
      const beta = release("900.12.0-beta.2", data);
      await publish(beta, data);
      await assert.rejects(args("check"), /No recent beta/);
      const tag = { draft: false, prerelease: true, tag_name: "v900.12.0-beta.1" };
      gh.beta = [
        tag,
        { ...tag, draft: true, tag_name: "v5.1.0-beta.1" },
        { ...tag, tag_name: "v9.1.0" },
        { ...tag, tag_name: "v../foo" },
      ];
      await assert.rejects(args("check"), /tag mismatch/);
      gh.beta.push({ ...tag, tag_name: "v" + beta.version });
      await args("check");
      assert.equal(JSON.parse((await get("latest.json")).payload).version, beta.version);
      await run(settings + tap(220, 678));
      await args("health");
      assert.equal((await get("health.json")).updates, "Signature verified");
      assert.equal((await run(settings + tap(130, 954) + shot("health"))).menu, "serviceHealth");
      const key = "engines/macos/" + r.version;
      await bucket.put(key, data.subarray(0, 4096));
      await assert.rejects(download(), /size/);
      const bad = Buffer.from(data);
      bad[100] ^= 1;
      await bucket.put(key, bad);
      await assert.rejects(download(), /damaged/);
      await assert.rejects(access(join(dir, "active.json")));
      await bucket.put(key, data);
      await download();
      assert(gh.requests.includes(gh.prefix + "download/v" + r.version + "/folio-macos"));
      assert.equal((await state()).pending, "a");
      await run(settings + shot("ready"));
      await run(settings + tap(545, 491));
      assert.equal((await state()).pending, null);
      await download();
      await closeFromUpdates(false);
      assert.equal((await state()).pending, "a");
      await closeFromUpdates(true);
      assert.equal((await state()).active, "a");
      assert.equal((await state()).previous, "");
      await run(settings + tap(160, 826) + tap(160, 826));
      assert.equal((await state()).pending, "");
      await closeFromUpdates(false);
      await closeFromUpdates(true);
      assert.equal((await state()).active, "");
      assert.equal((await state()).previous, "a");
      await writeFile(marker, "");
      await run("", true);
      assert.equal((await state()).active, "a");
      await assert.rejects(access(marker));
      const next = release("900.12.0", data);
      await publish(next, data);
      await args("check");
      await download();
      assert.equal((await state()).pending, "b");
      // The process is interrupted between selecting and confirming a trial.
      const child = execute(bin, [], { env: { ...env, FOLIO_PANEL: panel }, timeout: 20000 });
      for (let i = 0; i < 200 && (await state()).trial !== "b"; i++)
        await new Promise((r) => setTimeout(r, 20));
      assert.equal((await state()).trial, "b");
      child.child.kill("SIGKILL");
      await assert.rejects(child);
      await run("", true);
      assert.equal((await state()).active, "a");
      assert.equal((await state()).trial, null);
      await download();
      await writeFile(join(dir, "slot-b", "folio"), bad);
      await run("", true);
      assert.equal((await state()).active, "a");
      await bucket.put("channels/stable.json", JSON.stringify(r));
      await assert.rejects(args("check"), /Stale/);
      assert.equal(await readFile(note, "utf8"), "preserve me");
      assert.equal((await stat(join(dir, "slot-a", "folio"))).size, data.length);
    } finally {
      gh.close();
      await rm(root, { recursive: true, force: true });
    }
  },
);

test("publisher refuses damaged content and downgrades, resumes partial uploads and advances channels last", async () => {
  const { publish: push } = await import("../scripts/publish.mjs");
  const objects = new Map();
  let interrupt = true;
  const request = async (path, opts = {}) => {
    if (!opts.method)
      return objects.has(path)
        ? new Response(objects.get(path), { headers: { ETag: '"old"' } })
        : new Response(null, { status: 404 });
    if (path.includes("engines/macos") && interrupt) return new Response(null, { status: 503 });
    if (objects.has(path) && opts.headers["If-Match"] !== '"old"')
      return new Response(null, { status: 412 });
    if (!objects.has(path)) assert.equal(opts.headers["If-None-Match"], "*");
    objects.set(path, opts.body);
    return new Response();
  };
  const runtime = Buffer.from("folio-kindle-runtime/1");
  const engines = { kindle: runtime, macos: runtime };
  const fullRelease = version => {
    const record = release(version, runtime);
    record.targets["kindle-runtime"] = envelope(pair.privateKey, "kindle-runtime", version, runtime, summary);
    return record;
  };
  const r = fullRelease("1.0.0");
  await assert.rejects(
    push(request, r, { ...engines, kindle: Buffer.concat([runtime, Buffer.from("wrong")]) }, pair.publicKey),
    /mismatch/,
  );
  await assert.rejects(push(request, r, engines, pair.publicKey), /503/);
  assert(!objects.has("channels/stable.json"));
  interrupt = false;
  await push(request, r, engines, pair.publicKey);
  await push(request, r, engines, pair.publicKey);
  await assert.rejects(push(request, fullRelease("0.9.0"), engines, pair.publicKey), /downgrade/);
  await push(request, fullRelease("1.1.0-beta.1"), engines, pair.publicKey);
  assert.equal(JSON.parse(objects.get("channels/stable.json")).version, "1.0.0");
  await push(request, fullRelease("1.1.0"), engines, pair.publicKey);
  assert.equal(JSON.parse(objects.get("channels/stable.json")).version, "1.1.0");
});

const legacy = process.env.FOLIO_LEGACY_BIN && resolve(process.env.FOLIO_LEGACY_BIN);
test(
  "0.10.0 Worker install boots the new editor and takes a second signed update with Worker offline",
  { skip: !legacy || !bin, timeout: 120000 },
  async () => {
    const root = await mkdtemp(join(tmpdir(), "folio-bridge-"));
    const gh = await githubFixture(bucket, base);
    const dir = join(root, "updates");
    const panel = join(root, "panel");
    const env = { ...process.env, FOLIO_ROOT: root };
    const args = (path, ...a) => execute(path, ["--update", ...a], { env, timeout: 15000 });
    const open = async () => {
      const job = execute(legacy, [], { env: { ...env, FOLIO_PANEL: panel }, timeout: 20000 });
      job.child.stdin.end("state\nquit\n");
      return JSON.parse((await job).stdout.trim().split("\n").at(-1));
    };
    const state = async () => JSON.parse(await readFile(join(dir, "active.json")));
    try {
      await mkdir(dir);
      const trust = JSON.stringify({
        origin: gh.origin,
        mcpOrigin: "https://example.org",
        publicKey: pair.publicKey
          .export({ format: "der", type: "spki" })
          .subarray(-32)
          .toString("base64"),
      });
      await writeFile(join(dir, "trust.json"), trust);
      await writeFile(panel, Buffer.alloc(1860 * 2480 + 64));
      const original = await readFile(bin);
      const version = original
        .toString("latin1")
        .match(/folio-engine\/(\d+\.\d+\.\d+(?:-beta\.\d+)?)\/schema1/)[1];
      const bridge = release(version, original);
      const beta = bridge.channel === "beta";
      await writeFile(join(dir, "settings.json"), JSON.stringify({ beta }));
      await publish(bridge, original);
      await args(legacy, "check");
      await args(legacy, "download", JSON.parse(bridge.targets.macos.payload).sha256);
      assert(gh.requests.every((p) => p.startsWith("/v1/")));
      gh.legacy = false;
      gh.requests = [];
      assert.equal((await open()).engine, "folio-engine/" + version + "/schema1");
      assert.equal((await state()).active, "a");
      const upgraded = join(dir, "slot-a", "folio");
      const next = release(beta ? "901.0.0-beta.1" : "901.0.0", original);
      if (beta) gh.beta = [{ draft: false, prerelease: true, tag_name: "v" + next.version }];
      await publish(next, original);
      await args(upgraded, "check");
      await args(upgraded, "download", JSON.parse(next.targets.macos.payload).sha256);
      assert.equal((await state()).pending, "b");
      await open();
      assert.equal((await state()).active, "b");
      assert.equal((await state()).previous, "a");
      assert.equal(await readFile(join(dir, "trust.json"), "utf8"), trust);
      assert(!gh.requests.some((p) => p.startsWith("/v1/")));
      assert(gh.requests.includes(gh.prefix + "download/v" + next.version + "/folio-macos"));
    } finally {
      gh.close();
      await rm(root, { recursive: true, force: true });
    }
  },
);
