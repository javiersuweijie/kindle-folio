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

test("GitHub installers and Worker bridge use the same signed editor files", async () => {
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
    assert.deepEqual(readdirSync(join(dir, "dist")).sort(), [
      "Folio-Kindle-Scribe.zip",
      "Folio-Mac-M1.zip",
      "Folio-R2-Bridge.zip",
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
    run("unzip", ["-q", "dist/Folio-R2-Bridge.zip", "-d", "extracted"]);
    const folder = join(dir, "extracted");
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
    mkdirSync(join(dir, "engines"));
    for (const platform of ["kindle", "macos"]) write("engines/" + platform, engines[platform]);
    run(process.execPath, [script, "bridge", version, "keys"]);
    assert.deepEqual(loadRelease(join(dir, "r2-upload")), { record, engines });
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
    write("extracted/catalog/0.10.1.json", "{}");
    assert.throws(() => loadRelease(folder), /disagree/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
