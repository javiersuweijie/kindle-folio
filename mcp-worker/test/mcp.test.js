import { upload } from "../scripts/upload.js";
import assert from "node:assert/strict";
import { test, before, after } from "node:test";
import { Miniflare } from "miniflare";
import { createHash, randomBytes } from "node:crypto";
import { mkdir, mkdtemp, readFile, writeFile, rm, readdir } from "node:fs/promises";
import { existsSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { execFile } from "node:child_process";
import { promisify } from "node:util";

const standalone = existsSync("test/fixtures/dav.js");
const webdav = standalone ? "test/fixtures/dav.js" : "../worker/src/index.js";
const planner = standalone ? "test/fixtures/Folio-One-Week.pdf" : "../tests/Folio-One-Week.pdf";
const origin = "https://mcp.example.test";
const resource = origin + "/mcp";
const key = randomBytes(32).toString("hex");
const davPassword = randomBytes(24).toString("hex");
const config = {
  compatibilityDate: "2026-06-01",
  modules: true,
  r2Buckets: { NOTES: "shared-test" },
};
const bin = process.env.FOLIO_BIN;
let mf, store, dav, reader, writer;

function request(url, init) {
  return mf.dispatchFetch(origin + url, { ...init, redirect: "manual" });
}
async function expect(res, status) {
  assert.equal(res.status, status, res.status === status ? undefined : await res.text());
  return res;
}
async function beginLogin() {
  const redirect_uri = "http://127.0.0.1:25252/callback";
  const reg = await expect(
    await request("/register", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        client_name: "Folio testing",
        redirect_uris: [redirect_uri],
        token_endpoint_auth_method: "none",
        grant_types: ["authorization_code", "refresh_token"],
        response_types: ["code"],
      }),
    }),
    201,
  );
  const { client_id } = await reg.json();
  const verifier = randomBytes(48).toString("base64url");
  const challenge = createHash("sha256").update(verifier).digest("base64url");
  const auth = new URLSearchParams({
    client_id,
    redirect_uri,
    resource,
    response_type: "code",
    state: "test-state",
    code_challenge: challenge,
    code_challenge_method: "S256",
    scope: "folio:read",
  });
  const prompt = await expect(await request("/authorize?" + auth), 200);
  // This test client supplies Origin manually. Browsers send "null" instead
  // when a form is served with Referrer-Policy: no-referrer.
  assert.equal(prompt.headers.get("Referrer-Policy"), "strict-origin");
  const html = await prompt.text();
  assert.match(html, /127\.0\.0\.1/);
  const handle = /name="handle" value="([^"]+)"/.exec(html)[1];
  const headers = {
    Origin: origin,
    Cookie: prompt.headers.get("set-cookie").split(";")[0],
    "Content-Type": "application/x-www-form-urlencoded",
  };
  return { handle, headers, client_id, redirect_uri, verifier };
}
async function login(write) {
  const { handle, headers, client_id, redirect_uri, verifier } = await beginLogin();
  const form = { handle, decision: "approve", ...(write && { write: "yes" }) };
  const wrong = await expect(
    await request("/authorize", {
      method: "POST",
      headers,
      body: new URLSearchParams({ ...form, key: "wrong" }),
    }),
    403,
  );
  assert.match(await wrong.text(), /Incorrect owner key/);
  const approved = await expect(
    await request("/authorize", {
      method: "POST",
      headers,
      body: new URLSearchParams({ ...form, key }),
    }),
    302,
  );
  assert.equal(approved.headers.get("Referrer-Policy"), "no-referrer");
  const back = new URL(approved.headers.get("location"));
  assert.equal(back.searchParams.get("state"), "test-state");
  const token = await expect(
    await request("/token", {
      method: "POST",
      headers: { "Content-Type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({
        grant_type: "authorization_code",
        client_id,
        redirect_uri,
        resource,
        code: back.searchParams.get("code"),
        code_verifier: verifier,
      }),
    }),
    200,
  );
  return (await token.json()).access_token;
}
async function rpc(token, method, params = {}) {
  const res = await expect(
    await request("/mcp", {
      method: "POST",
      headers: {
        Authorization: "Bearer " + token,
        "Content-Type": "application/json",
        Accept: "application/json, text/event-stream",
        "MCP-Protocol-Version": "2025-11-25",
      },
      body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
    }),
    200,
  );
  return res.json();
}
async function tool(name, args = {}, token = writer) {
  const { result, error } = await rpc(token, "tools/call", { name, arguments: args });
  assert(!error, JSON.stringify(error));
  assert(!result.isError, result.content[0].text);
  return result;
}
async function fails(name, args, pattern) {
  const { result } = await rpc(writer, "tools/call", { name, arguments: args });
  assert(result.isError);
  assert.match(result.content[0].text, pattern);
}
async function setup(allowWrites, ownerKey) {
  return {
    host: "127.0.0.1",
    port: 0,
    workers: [
      {
        ...config,
        name: "webdav",
        script: await readFile(webdav, "utf8"),
        bindings: { DAV_USERNAME: "folio", DAV_PASSWORD: davPassword },
      },
      {
        ...config,
        name: "mcp",
        routes: ["mcp.example.test/*"],
        modules: [
          { type: "ESModule", path: "dist/index.js" },
          {
            type: "CompiledWasm",
            path: "dist/" + (await readdir("dist")).find((f) => f.endsWith(".wasm")),
          },
        ],
        compatibilityFlags: ["nodejs_compat", "global_fetch_strictly_public"],
        kvNamespaces: ["OAUTH_KV"],
        bindings: { MCP_OWNER_KEY: ownerKey, ALLOW_WRITES: allowWrites },
      },
    ],
  };
}
before(async () => {
  mf = new Miniflare(await setup("true", key));
  dav = new URL("/dav/", await mf.ready);
  store = await mf.getR2Bucket("NOTES", "mcp");
  reader = await login(false);
  writer = await login(true);
});
after(async () => {
  await mf?.dispose();
});

test("consent requires a same-origin form and cancellation returns without a code", async () => {
  const { handle, headers, redirect_uri } = await beginLogin();
  const cancel = (headers) =>
    request("/authorize", {
      method: "POST",
      headers,
      body: new URLSearchParams({ handle, decision: "deny" }),
    });
  for (const sentOrigin of [null, "null", "https://other.example.test"]) {
    const invalid = new Headers(headers);
    if (sentOrigin === null) invalid.delete("Origin");
    else invalid.set("Origin", sentOrigin);
    const refused = await expect(await cancel(invalid), 403);
    assert.match(await refused.text(), /could not verify this form/);
  }
  const denied = await expect(await cancel(headers), 302);
  assert.equal(denied.headers.get("Referrer-Policy"), "no-referrer");
  const back = new URL(denied.headers.get("location"));
  assert.equal(back.origin + back.pathname, redirect_uri);
  assert.equal(back.searchParams.get("error"), "access_denied");
  assert.equal(back.searchParams.get("state"), "test-state");
  assert.equal(back.searchParams.has("code"), false);
});

test("the public challenge, both resource discovery paths and issuer agree", async () => {
  const metadata = "/.well-known/oauth-protected-resource";
  for (const method of ["GET", "POST"]) {
    const challenge = await expect(await request("/mcp", { method }), 401);
    const advertised = /resource_metadata="([^"]+)"/.exec(
      challenge.headers.get("WWW-Authenticate"),
    );
    assert.equal(advertised?.[1], origin + metadata + "/mcp");
  }
  const canonical = await (await expect(await request(metadata + "/mcp"), 200)).json();
  assert.equal(canonical.resource, resource);
  assert.deepEqual(canonical.authorization_servers, [origin]);
  assert.deepEqual(await (await expect(await request(metadata), 200)).json(), canonical);
  await expect(await request(metadata, { method: "HEAD" }), 200);
  await expect(await request(metadata, { method: "OPTIONS" }), 204);
  await expect(await request(metadata + "/other"), 404);
  const issuer = await (
    await expect(await request("/.well-known/oauth-authorization-server"), 200)
  ).json();
  assert.equal(issuer.issuer, origin);
  assert.equal(issuer.authorization_endpoint, origin + "/authorize");
  assert.equal(issuer.token_endpoint, origin + "/token");
  assert.equal(issuer.registration_endpoint, origin + "/register");
  assert(issuer.code_challenge_methods_supported.includes("S256"));
});

test("incomplete configuration identifies only the failed settings and keeps OAuth closed", async () => {
  const invalid = "too-short-test-value";
  for (const [setting, remove] of [
    ["MCP_OWNER_KEY", (w) => delete w.bindings.MCP_OWNER_KEY],
    ["MCP_OWNER_KEY", (w) => (w.bindings.MCP_OWNER_KEY = invalid)],
    ["OAUTH_KV", (w) => delete w.kvNamespaces],
    ["NOTES", (w) => delete w.r2Buckets],
  ]) {
    const options = await setup("false", key);
    remove(options.workers[1]);
    const incomplete = new Miniflare(options);
    try {
      for (const endpoint of [
        "/mcp",
        "/.well-known/oauth-protected-resource/mcp",
        "/.well-known/oauth-authorization-server",
        "/register",
        "/authorize",
        "/token",
      ]) {
        const method = ["/register", "/token", "/mcp"].includes(endpoint) ? "POST" : "GET";
        const res = await expect(
          await incomplete.dispatchFetch(origin + endpoint, { method }),
          503,
        );
        assert.equal(res.headers.get("cache-control"), "no-store");
        const problem = await res.text();
        assert(problem.includes(setting));
        for (const name of ["MCP_OWNER_KEY", "OAUTH_KV", "NOTES"])
          if (name !== setting) assert(!problem.includes(name));
        assert(!problem.includes(key) && !problem.includes(invalid));
      }
    } finally {
      await incomplete.dispose();
    }
  }
});

test("Separate read and write grants, initialization and all tool names", async () => {
  const init = await rpc(reader, "initialize", {
    protocolVersion: "2025-11-25",
    capabilities: {},
    clientInfo: { name: "tests", version: "1" },
  });
  assert.equal(init.result.serverInfo.name, "folio");
  const names = async (token) => (await rpc(token, "tools/list")).result.tools.map((t) => t.name).sort();
  const reads = [
    "list_notebooks",
    "search_notes",
    "read_note",
    "get_notebook_page",
    "list_pdfs",
    "get_pdf_with_annotations",
    "get_recent_changes",
    "list_tasks",
  ];
  assert.deepEqual(await names(reader), reads.sort());
  assert.deepEqual(await names(writer), [...reads, "upload_pdf", "create_note", "edit_note"].sort());
  const denied = await rpc(reader, "tools/call", {
    name: "create_note",
    arguments: { path: "x.md", content: "no" },
  });
  assert(denied.error || denied.result.isError);
  assert.equal(await store.head("vault/x.md"), null);
});

const note = "Ideas/夏.md";
const original =
  "# Summer\n- [ ] One\n* [x] Done\n- [ ] Two\n~~~\n- [ ] Code sample\n~~~\nTranscript: 夏日海边\n";
test("Markdown and saved transcripts, nested folders, cursor paging and tasks", async () => {
  await tool("create_note", { path: note, content: original });
  const view = (await tool("list_notebooks")).structuredContent;
  assert.deepEqual(view.folders.items, ["Ideas"]);
  assert.deepEqual((await tool("list_notebooks", { folder: "Ideas" })).structuredContent.notes.items, [
    note,
  ]);
  const found = (await tool("search_notes", { query: "夏日", folder: "Ideas" }, reader))
    .structuredContent;
  assert.equal(found.items[0].line, 8);
  const tasks = (await tool("list_tasks", { limit: 1 })).structuredContent;
  assert.equal(tasks.items[0].text, "One");
  const rest = (await tool("list_tasks", { cursor: tasks.nextCursor })).structuredContent;
  assert.deepEqual(
    rest.items.map((i) => i.text),
    ["Two"],
  );
  const latest = (await tool("get_recent_changes")).structuredContent;
  assert.equal(latest.items[0].path, note);
  const auth = "Basic " + Buffer.from("folio:" + davPassword).toString("base64");
  const response = await expect(
    await fetch(new URL(note, dav), { headers: { Authorization: auth } }),
    200,
  );
  assert.equal(await response.text(), original);
});

test("atomic literal edits, ambiguity, overlaps, stale etags and concurrent writes", async () => {
  const read = async () => (await tool("read_note", { path: note })).structuredContent;
  const old = await read();
  const edit = (oldText, newText) => ({ oldText, newText });
  const first = edit("One", "Two");
  await fails("edit_note", { path: note, edits: [first, edit("- [ ]", "")] }, /multiple/);
  await fails("edit_note", { path: note, edits: [first, edit("missing", "")] }, /did not match/);
  await fails("edit_note", { path: note, edits: [first, edit("] One", "")] }, /overlap/);
  assert.deepEqual(await read(), old);
  await tool("edit_note", { path: note, edits: [first, edit("Two", "$& literal")], etag: old.etag });
  assert.equal(
    (await read()).content,
    original.replace("Two", () => "$& literal").replace("One", "Two"),
  );
  await fails("edit_note", { path: note, edits: [edit("Summer", "Winter")], etag: old.etag }, /changed/);
  const etag = (await read()).etag;
  const results = await Promise.all(
    ["Spring", "Winter"].map((word) =>
      rpc(writer, "tools/call", {
        name: "edit_note",
        arguments: { path: note, etag, edits: [edit("Summer", word)] },
      }),
    ),
  );
  assert.equal(results.filter((r) => !r.result.isError).length, 1);
  for (const path of [
    note,
    "ideas/夏.md",
    "Ideas/../x.md",
    ".obsidian/a.md",
    "Archive/Folio/tmp.md",
    "FolioPDF/new.md",
    "Notebooks/Test · loop.md",
    "Folio/Plan/Plan.md",
    "a//b.md",
  ]) {
    await fails("create_note", { path, content: "no" }, /./);
  }
});

const plan = await readFile(planner);
const pdfArgs = { filename: "Planner.pdf", base64: plan.toString("base64") };
let pdfId;
test("PDF upload publishes a complete Folio book with correct IDs, original, pages and index", async () => {
  await fails("upload_pdf", { ...pdfArgs, base64: "YWJjZGVm" }, /PDF/);
  const pdf = (await tool("upload_pdf", pdfArgs)).structuredContent;
  pdfId = pdf.id;
  assert.equal(pdf.pages, 12);
  const saved = await store.get("vault/" + pdf.original);
  assert.deepEqual(Buffer.from(await saved.arrayBuffer()), plan);
  const book = await (await store.get("vault/FolioPDF/" + pdf.id + ".folio")).json();
  assert.equal(book.pdf, createHash("sha256").update(plan).digest("hex").slice(0, 24) + ".pdf");
  assert.equal(book.pages[11].pdf, 11);
  assert.equal((await tool("list_pdfs")).structuredContent.items[0].title, "Planner");
  assert.equal((await tool("list_notebooks", { folder: "PDFs" })).structuredContent.items[0].id, pdfId);
  assert.deepEqual((await tool("list_notebooks", { folder: "Ideas" })).structuredContent.items, []);
  assert.deepEqual(
    (await tool("get_pdf_with_annotations", { id: pdf.id })).structuredContent.annotatedPages,
    [],
  );
  await fails("upload_pdf", pdfArgs, /Already/);
});

test(
  "Folio engine downloads MCP notes and PDF, writes on it, and publishes pen and PDF previews",
  { skip: !bin },
  async () => {
    const root = await mkdtemp(path.join(tmpdir(), "folio-mcp-"));
    const opts = { env: { ...process.env, FOLIO_ROOT: root }, timeout: 90000 };
    const sync = () => promisify(execFile)(bin, ["--worker", "sync"], opts);
    async function run(script) {
      const result = promisify(execFile)(bin, [], opts);
      result.child.stdin.end(script + "state\n");
      return JSON.parse((await result).stdout.trim().split("\n").at(-1));
    }
    try {
      for (const dir of ["books", "notes"]) await mkdir(path.join(root, dir));
      await writeFile(
        path.join(root, "folio.json"),
        JSON.stringify({
          sync_pdfs: true,
          webdav: { enabled: true, url: dav.href, username: "folio", password: davPassword },
        }),
      );
      await sync();
      const local = await readFile(path.join(root, "notes", note), "utf8");
      assert.equal(local, (await tool("read_note", { path: note })).structuredContent.content);
      const last = path.join(root, "last-book");
      await writeFile(last, pdfId);
      const ink = "pen down 435 918 0.5\npen move 720 918 0.6\npen up 880 918 0.8\n";
      const drawn = await run(ink);
      assert.equal(drawn.pages, 12);
      assert.equal(drawn.items, 1);
      assert(drawn.links);
      const created = await run(
        "key 49 1\npaste " + Buffer.from("Workshop").toString("hex") + "\nkey 28 0\n" + ink,
      );
      assert.equal(created.items, 1);
      const id = (await readFile(last, "utf8")).trim();
      await sync();
      const mark = await tool("get_pdf_with_annotations", { id: pdfId });
      assert.equal(mark.structuredContent.page, 1);
      assert.equal(mark.content[1].mimeType, "image/png");
      assert.deepEqual(
        Buffer.from(mark.content[1].data, "base64"),
        await readFile(path.join(root, "notes/Folio/Planner/Pages/Page-001.png")),
      );
      const page = await tool("get_notebook_page", { id, page: 1 });
      assert.equal(page.content[1].type, "image");
      assert.equal(page.content[1].mimeType, "image/png");
      const tap = (x, y) => {
        const xy = Math.round(x * 2.5) + " " + Math.round(y * 2.5);
        return "touch down " + xy + "\ntouch up " + xy + "\n";
      };
      const upgrade = tap(707, 37) + tap(510, 708) + tap(490, 543);
      const layered = await run(upgrade + tap(682, 570) + ink.replaceAll("918", "1128"));
      assert.equal(layered.layers, true);
      await sync();
      const upper = await tool("get_notebook_page", { id, page: 1 });
      assert.notEqual(upper.content[1].data, page.content[1].data);
      assert.deepEqual((await tool("list_notebooks")).structuredContent.items.find((b) => b.id === id).annotatedPages, [1]);
      await run(tap(682, 432));
      await sync();
      assert.deepEqual((await tool("list_notebooks")).structuredContent.items.find((b) => b.id === id).annotatedPages, []);
      await sync();
      assert.match(await readFile(path.join(root, "worker-v2.txt"), "utf8"), /Review 0/);
    } finally {
      await rm(root, { recursive: true, force: true });
    }
  },
);

test("SVG to PNG, PDF annotations, grouped Trash, legacy deletion and reset isolation", async () => {
  const svg =
    '<svg xmlns="http://www.w3.org/2000/svg" width="744" height="992"><path d="M20 20 L240 90" stroke="#000000"/></svg>';
  await store.put("vault/Ink/HTMD_loop_1.svg", svg);
  await store.put("vault/Notebooks/Loop · loop.md", "My selection");
  const page = await tool("get_notebook_page", { id: "loop", page: 1 });
  const png = Buffer.from(page.content[1].data, "base64");
  assert.equal(png.subarray(0, 8).toString("hex"), "89504e470d0a1a0a");
  const layer = "vault/FolioPDF/" + pdfId + ".folio";
  const book = await (await store.get(layer)).json();
  for (const num of [2, 5]) {
    const path = "Ink/HTMD_" + pdfId + "_" + num + ".png";
    book.folio_assets[path] = [createHash("sha256").update(png).digest("hex"), null];
    book.pages[num - 1].items.push({ kind: "pen" });
    await store.put("vault/" + path, png);
  }
  await store.put(layer, JSON.stringify(book));
  const mark = await tool("get_pdf_with_annotations", { id: pdfId, page: 2 });
  assert.equal(mark.structuredContent.nextPage, 5);
  assert.deepEqual(Buffer.from(mark.content[1].data, "base64"), png);
  const deleted = Date.now();
  await store.put(
    "folio-control/trash-v1.json",
    JSON.stringify([
      { key: "f:" + note, deleted },
      { key: "b:" + pdfId, deleted },
      { key: "f:Notebooks/Loop · loop.md", deleted },
    ]),
  );
  await fails("get_notebook_page", { id: "loop", page: 1 }, /not found/);
  await fails("read_note", { path: note }, /unavailable/);
  await fails("create_note", { path: note, content: "new" }, /deleted/);
  assert.equal((await tool("list_pdfs")).structuredContent.total, 0);
  assert.deepEqual((await tool("search_notes", { query: "夏日" })).structuredContent.items, []);
  const generation = "b".repeat(32);
  await store.put(
    "folio-control/reset-v1.json",
    JSON.stringify({ version: 1, generation, previous: "0".repeat(32), request: "c".repeat(32) }),
  );
  assert.deepEqual((await tool("list_notebooks")).structuredContent.items, []);
  await tool("create_note", { path: note, content: "New library" });
  const key = "folio-vaults/" + generation + "/" + note;
  assert.equal(await (await store.get(key)).text(), "New library");
  assert.notEqual(await (await store.get("vault/" + note)).text(), "New library");
});

test("upload command completes SDK discovery, loopback OAuth and PDF import after a vault reset", async () => {
  const result = await upload(
    resource,
    planner,
    async (url, init) => {
      assert.equal(new URL(url).origin, origin);
      return mf.dispatchFetch(String(url), init);
    },
    async (line) => {
      const url = new URL(line.split("\n").at(-1));
      const prompt = await expect(await request(url.pathname + url.search), 200);
      const handle = /name="handle" value="([^"]+)"/.exec(await prompt.text())[1];
      const headers = {
        Origin: origin,
        Cookie: prompt.headers.get("set-cookie").split(";")[0],
        "Content-Type": "application/x-www-form-urlencoded",
      };
      const res = await expect(
        await request("/authorize", {
          method: "POST",
          headers,
          body: new URLSearchParams({ handle, key, write: "yes", decision: "approve" }),
        }),
        302,
      );
      const back = new URL(res.headers.get("Location"));
      assert.equal(back.hostname, "127.0.0.1");
      await expect(await fetch(back), 200);
    },
  );
  assert.equal(result.pages, 12);
  assert.equal(result.title, "Folio-One-Week");
  assert.equal((await tool("list_pdfs")).structuredContent.items[0].title, result.title);
});

test("search continues beyond sparse batches and loose PDFs are discoverable", async () => {
  await Promise.all(
    Array.from({ length: 27 }, (_, i) =>
      store.put(
        "folio-vaults/" + "b".repeat(32) + "/More/" + String(i).padStart(2, "0") + ".md",
        i === 26 ? "Saved transcript" : "Paper",
      ),
    ),
  );
  await store.put("folio-vaults/" + "b".repeat(32) + "/More/Reference.pdf", plan);
  const query = { folder: "More", query: "transcript" };
  const page = (await tool("search_notes", query)).structuredContent;
  assert.deepEqual(page.items, []);
  assert(page.nextCursor);
  const rest = (await tool("search_notes", { ...query, cursor: page.nextCursor })).structuredContent;
  assert.equal(rest.items[0].path, "More/26.md");
  assert.equal(
    (await tool("list_pdfs")).structuredContent.attachments.items[0].path,
    "More/Reference.pdf",
  );
});

test("read-only deployment overrides write consent and rotating the owner key revokes connections", async () => {
  await mf.setOptions(await setup("false", key));
  const grant = await login(true);
  assert.equal((await rpc(grant, "tools/list")).result.tools.length, 8);
  assert.equal((await rpc(writer, "tools/list")).result.tools.length, 8);
  await mf.setOptions(await setup("false", randomBytes(32).toString("hex")));
  await expect(
    await request("/mcp", { method: "POST", headers: { Authorization: "Bearer " + grant } }),
    403,
  );
});
