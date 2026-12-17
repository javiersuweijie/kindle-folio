// Exercise the actual GUI executable with an isolated library and temporary key.
// Run on Windows, or pass the MinGW build with Wine available on Linux.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { generateKeyPairSync } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { envelope } from "../updates-worker/scripts/release.mjs";

const native = process.platform === "win32";
const windowsPath = (file) => native ? file : "Z:" + file.replaceAll("/", "\\");
const exe = resolve(process.argv[2]);
const root = mkdtempSync(join(tmpdir(), "Folio Windows "));
const updates = join(root, "updates");
const save = (file, value) => writeFileSync(join(updates, file), JSON.stringify(value));
const active = () => JSON.parse(readFileSync(join(updates, "active.json")));
function run(args, input = "") {
  const proc = spawnSync(native ? exe : "wine64", native ? args : [exe, ...args], {
    input, encoding: "utf8", timeout: 60000,
    env: { ...process.env, FOLIO_ROOT: windowsPath(root) },
  });
  if (proc.error) throw proc.error;
  assert.equal(proc.status, 0, proc.stderr || "Windows process failed");
  return proc.stdout.trim().split(/\r?\n/).filter(s => s.startsWith("{")).map(s => JSON.parse(s));
}
const launch = () => run(["--smoke-test"]);
try {
  mkdirSync(join(updates, "slot-a"), { recursive: true });
  save("settings.json", { manual: true });
  launch();
  const title = "Windows 筆記";
  const [book, undo, redo, missing, pdf] = run(["--script"], [
    "key 49 1", "paste " + Buffer.from(title).toString("hex"), "key 28 0",
    "pen down 320 400 0.5", "pen move 440 460 0.8", "pen up 520 530 0.6",
    "state", "key 44 1", "state", "key 44 3", "state",
    "import " + windowsPath(join(root, "absent.pdf")), "state",
    "import " + windowsPath(resolve("tests/Folio-One-Week.pdf")), "state", "",
  ].join("\n"));
  assert.equal(book.title, title);
  assert.deepEqual([book.items, undo.items, redo.items], [1, 0, 1]);
  assert.equal(missing.bookId, book.bookId);
  assert.ok(missing.status);
  assert.equal(pdf.pages, 12);
  assert.equal(pdf.links.length, 18);
  const stored = join(root, "books", book.bookId + ".json");
  const savedBook = readFileSync(stored);
  console.log("Windows window, Unicode text, ink, undo, redo and linked PDF passed");

  const data = readFileSync(exe);
  const base = book.engine.split("/")[1];
  assert.ok(data.includes(Buffer.from(book.engine)));
  if (process.env.FOLIO_UPDATE_PUBLIC_KEY)
    assert.ok(data.includes(Buffer.from(process.env.FOLIO_UPDATE_PUBLIC_KEY)));
  const keys = generateKeyPairSync("ed25519");
  save("trust.json", { origin: "https://github.com",
    publicKey: keys.publicKey.export({ type: "spki", format: "der" }).subarray(-32).toString("base64") });
  const stage = (bytes, platform = "windows-x64") => {
    writeFileSync(join(updates, "slot-a", "folio.exe"), bytes);
    save("slot-a/release.json", envelope(keys.privateKey, platform, "999.0.0", data, ["Trial"]));
    save("active.json", { base, pending: "a" });
  };
  stage(data, "macos");
  launch();
  assert.match(active().notice, /damaged/);
  const bad = Buffer.from(data);
  bad[8192] ^= 1;
  stage(bad);
  launch();
  assert.match(active().notice, /damaged/);
  stage(data);
  launch();
  assert.equal(active().active, "a");
  assert.equal(active().previous, "");
  assert.equal(active().trial, null);
  save("active.json", { ...active(), trial: "b" });
  launch();
  assert.match(active().notice, /Interrupted trial/);
  assert.equal(active().active, "a");
  writeFileSync(join(root, "force-rollback"), "");
  launch();
  assert.equal(active().active, "");
  assert.deepEqual(readFileSync(stored), savedBook);
  console.log("Wrong platform and damaged update rejected, signed trial, restart, recovery and rollback passed");
} finally {
  rmSync(root, { recursive: true, force: true, maxRetries: 5 });
}
