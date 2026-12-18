import assert from "node:assert/strict";
import { test } from "node:test";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { checkTag, prepare } from "../scripts/github.mjs";
import { loadRelease, publish } from "../scripts/publish.mjs";
import { publicKeyFromTrust, verifyRelease } from "../scripts/release.mjs";

test("stable and prerelease versions advance independently", () => {
  const tags = ["checkpoint-0.10.0", "v0.10.1", "v0.11.0-beta.2"];
  checkTag("0.10.2", tags);
  checkTag("0.11.0-beta.3", tags);
  for (const tag of ["0.10.1", "0.9.9", "0.11.0-beta.1", "0.11.0-beta.2"])
    assert.throws(() => checkTag(tag, tags), /replace or downgrade/);
});

test("GitHub notes and downloads use the signed release, with a separate optional local migration", async () => {
  const dir = mkdtempSync(join(tmpdir(), "folio-github-"));
  const script = resolve("scripts/release.mjs");
  const load = (path) => readFileSync(join(dir, path));
  const write = (path, bytes) => writeFileSync(join(dir, path), bytes);
  try {
    const run = (cmd, args, options = {}) => execFileSync(cmd, args, { cwd: dir, ...options });
    run(process.execPath, [script, "init", "https://github.com", "keys"]);
    const trust = JSON.parse(load("keys/trust.json"));
    const key = publicKeyFromTrust(trust);
    mkdirSync(join(dir, "builds/kindle/documents"), { recursive: true });
    mkdirSync(join(dir, "builds/mac"));
    write("builds/kindle/documents/Folio 2.sh", "launcher");
    write("builds/mac/Folio-Mac.zip", "bundle");
    const version = "0.10.1";
    for (const platform of ["kindle", "macos"]) {
      const data = Buffer.alloc(9000);
      if (platform === "kindle") {
        data.write("7f454c460101", "hex");
        data.writeUInt16LE(40, 18);
      } else data.write("cffaedfe0c000001", "hex");
      data.write("folio-engine/" + version + "/schema1", 128);
      data.write(trust.publicKey, 256);
      write(platform, data);
    }
    write("changes.txt", "Signed downloads");
    run(process.execPath, [script, "pack", version, "kindle", "macos", "changes.txt", "signed"], {
      env: { FOLIO_KEY_FILE: join(dir, "keys/signing.pem") },
    });
    const args = [join(dir, "signed"), join(dir, "builds"), join(dir, "dist")];
    assert.throws(
      () => prepare(...args, { publicKey: Buffer.alloc(32).toString("base64") }, []),
      /signature/,
    );
    prepare(...args, trust, []);
    const notes = load("signed/notes.md").toString();
    assert.ok(notes.includes("## What's new\n\n- Signed downloads\n"));
    for (const name of ["Folio-Kindle-Scribe.zip", "Folio-Mac-M1.zip"])
      assert.ok(notes.includes("/releases/download/v" + version + "/" + name));
    assert.ok(!notes.includes("Bridge.zip"));
    assert.deepEqual(readdirSync(join(dir, "dist")).sort(), [
      "Folio-Kindle-Scribe.zip",
      "Folio-Mac-M1.zip",
      "SHA256.txt",
      "folio-kindle",
      "folio-macos",
      "manifest.json",
    ]);
    assert.equal(
      run("unzip", ["-p", "dist/Folio-Kindle-Scribe.zip", "documents/Folio 2.sh"]).toString(),
      "launcher",
    );
    assert.equal(load("dist/Folio-Mac-M1.zip").toString(), "bundle");
    mkdirSync(join(dir, "engines"));
    for (const platform of ["kindle", "macos"]) write("engines/" + platform, load("dist/folio-" + platform));
    run(process.execPath, [script, "bridge", version, "keys"]);
    const folder = join(dir, "r2-upload");
    const checked = run(
      process.execPath,
      [resolve("scripts/publish.mjs"), "--verify", folder, "keys/trust.json"],
      { env: {} },
    );
    assert.match(checked.toString(), /Verified both editors.*No uploads/);
    const { record, engines } = loadRelease(folder);
    assert.deepEqual(record, JSON.parse(load("dist/manifest.json")));
    assert.deepEqual(loadRelease(join(dir, "signed")), { record, engines });
    verifyRelease(record, engines, key);
    for (const platform of ["kindle", "macos"]) {
      assert.deepEqual(engines[platform], load("dist/folio-" + platform));
    }
    const uploads = [];
    await publish(
      async (path, opts) => {
        if (!opts) return new Response(null, { status: 404 });
        uploads.push(path);
        assert.deepEqual(Buffer.from(opts.body), readFileSync(join(folder, path)));
        return new Response();
      },
      record,
      engines,
      key,
    );
    assert.deepEqual(uploads, [
      "engines/kindle/0.10.1",
      "engines/macos/0.10.1",
      "catalog/0.10.1.json",
      "channels/stable.json",
    ]);
    // Current GitHub releases serve one Windows download for both first
    // installation and updates. The existing raw Mac and Kindle URLs stay valid.
    const windows = Buffer.alloc(9000);
    windows.write("MZ");
    windows.writeUInt32LE(64, 60);
    windows.write("PE", 64);
    windows.writeUInt16LE(0x8664, 68);
    windows.writeUInt16LE(2, 86);
    windows.writeUInt16LE(0x20b, 88);
    windows.write("folio-engine/" + version + "/schema1", 128);
    windows.write(trust.publicKey, 256);
    const pack = () => run(process.execPath,
      [script, "pack", version, "kindle", "macos", "changes.txt", "all", "windows.exe"],
      { env: { FOLIO_KEY_FILE: join(dir, "keys/signing.pem") }, stdio: "pipe" });
    write("windows.exe", windows);
    pack();
    prepare(join(dir, "all"), join(dir, "builds"), join(dir, "current"), trust, []);
    const signed = JSON.parse(load("current/manifest.json"));
    const all = { ...engines, "windows-x64": load("current/Folio-Windows-x64.exe") };
    verifyRelease(signed, all, key);
    assert.deepEqual(all["windows-x64"], windows);
    assert.match(load("all/notes.md").toString(), /download\/v0.10.1\/Folio-Windows-x64\.exe/);
    assert.match(load("current/SHA256.txt").toString(), /  Folio-Windows-x64\.exe/);
    assert.equal(readdirSync(join(dir, "current")).length, 7);
    assert.throws(() => verifyRelease(signed, engines, key), /Missing Windows/);
    signed.targets["windows-x64"].signature = signed.targets.kindle.signature;
    assert.throws(() => verifyRelease(signed, all, key), /signature/);
    // The same single Kindle asset also serves the protocol 2 bootstrap.
    const packRuntime = () => run(process.execPath,
      [script, "pack", "0.12.0", "kindle", "macos", "changes.txt", "runtime", "windows.exe"],
      { env: { FOLIO_KEY_FILE: join(dir, "keys/signing.pem") }, stdio: "pipe" });
    for (const [name, data] of Object.entries(all)) {
      const updated = Buffer.from(data);
      updated.write("folio-engine/0.12.0/schema1", 128);
      write(name === "windows-x64" ? "windows.exe" : name, updated);
    }
    assert.throws(packRuntime, /Missing Kindle runtime protocol/);
    const kindle = load("kindle");
    kindle.write("folio-kindle-runtime/1", 512);
    write("kindle", kindle);
    packRuntime();
    prepare(join(dir, "runtime"), join(dir, "builds"), join(dir, "full"), trust, []);
    const dual = JSON.parse(load("full/manifest.json"));
    const next = { kindle, macos: load("macos"), "windows-x64": load("windows.exe") };
    verifyRelease(dual, next, key);
    const runtime = JSON.parse(dual.targets["kindle-runtime"].payload);
    const legacy = JSON.parse(dual.targets.kindle.payload);
    assert.equal(runtime.minimumLauncher, 2);
    assert.equal(runtime.runtimeProtocol, 1);
    assert.equal(legacy.minimumLauncher, 1);
    assert.equal(runtime.sha256, legacy.sha256);
    assert.match(load("runtime/notes.md").toString(), /via USB once/);
    assert.deepEqual(readdirSync(join(dir, "full")).sort(), readdirSync(join(dir, "current")).sort());
    dual.targets["kindle-runtime"] = dual.targets.kindle;
    assert.throws(() => verifyRelease(dual, next, key), /Engine mismatch/);
    delete dual.targets["kindle-runtime"];
    assert.throws(() => verifyRelease(dual, next, key), /Missing Kindle runtime signature/);
    for (const name of ["kindle", "macos"]) write(name, all[name]);
    windows.writeUInt16LE(0xaa64, 68);
    write("windows.exe", windows);
    assert.throws(pack, /Wrong engine architecture/);
    write("r2-upload/catalog/0.10.1.json", "{}");
    assert.throws(() => loadRelease(folder), /disagree/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
