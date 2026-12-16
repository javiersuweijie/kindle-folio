// Folio 0.6 WebDAV wire names. The Obsidian layout on disk is a local projection.
export class ToolError extends Error {}
export function check(condition, message) {
  if (!condition) throw new ToolError(message);
}
export const MiB = 1024 * 1024;
const encoder = new TextEncoder();
export const bytes = (value) => encoder.encode(value);
const resetKey = "folio-control/reset-v1.json";
const rev = /^[a-f0-9]{32}$/;
const initial = "0".repeat(32);
export const bookId = /^(?:loop|example\d+|[a-f0-9]+-[a-f0-9]+-[a-f0-9]+)$/;
const index = /^Notebooks\/([^/]+) · ([^/]+)\.md$/;
const dated = /^Notebooks\/([^/]+) - (\d{8}-\d{6}-[a-f0-9]{4})\.md$/;
const ink = /^Ink\/HTMD_([^/_]+)_(\d+(?:_\d+)*)\.(png|svg)$/;
const companion = /^FolioPDF\/([^/]+)\.(pdf|folio)$/;
const reserved = /^(?:FolioPDF|Notebooks|Ink|Folio|Archive\/Folio)(?:\/|$)/i;
const folded = (s) => s.normalize("NFC").toLowerCase();

export function info(path) {
  const md = index.exec(path) || dated.exec(path);
  const page = ink.exec(path);
  const part = companion.exec(path);
  const id = md?.[2] ?? page?.[1] ?? part?.[1];
  if (id && id.length <= 96 && bookId.test(id)) {
    return { key: "b:" + id, id, title: md?.[1], page: page?.[2], part: part?.[2] };
  }
  return { key: "f:" + path };
}

export function safePath(path) {
  const parts = path.split("/");
  return (
    parts.length <= 17 &&
    bytes(path).length <= 970 &&
    !/^Archive\/Folio(?:\/|$)/i.test(path) &&
    parts.every((s) => s && bytes(s).length <= 220 && !/^[.]|[. ]$|[\\/:*?"<>|\p{Cc}\p{Cs}]/u.test(s))
  );
}

function parseState(state) {
  const valid = (x) => typeof x === "string" && rev.test(x);
  check(
    state?.version === 1 &&
      valid(state.generation) &&
      state.generation !== initial &&
      valid(state.request) &&
      (state.previous === null || valid(state.previous)) &&
      state.previous !== state.generation,
    "Invalid Folio reset state.",
  );
  return state.generation;
}

export async function openVault(store) {
  const reset = await store.get(resetKey);
  const generation = reset ? parseState(await reset.json()) : initial;
  const prefix = reset ? "folio-vaults/" + generation + "/" : "vault/";
  const journal = "folio-control/trash-" + (reset ? generation : "v1") + ".json";
  const trash = await store.get(journal);
  const entries = trash ? await trash.json() : [];
  check(Array.isArray(entries), "Invalid Folio Trash journal.");
  const records = new Map();
  // Older clients recorded some book indexes under their individual file names.
  for (const row of entries) {
    check(
      typeof row?.key === "string" && Number.isSafeInteger(row.deleted),
      "Invalid Folio Trash entry.",
    );
    const key = row.key.startsWith("f:") ? info(row.key.slice(2)).key : row.key;
    if (key === row.key || !records.has(key)) records.set(key, row);
  }
  function visible(path) {
    const row = records.get(info(path).key);
    return safePath(path) && !row?.deleted && !row?.expired;
  }
  // Recheck before writes and before returning a result. Never switch a running
  // call to a new generation, even if the same path exists in the new library.
  async function verify() {
    const [now, bin] = await Promise.all([store.head(resetKey), store.head(journal)]);
    check(
      now?.etag === reset?.etag && bin?.etag === trash?.etag,
      "Vault or Trash changed during this operation. Check sync before retrying.",
    );
  }
  async function get(path, limit = 16 * MiB) {
    check(visible(path), "File unavailable.");
    const obj = await store.get(prefix + path);
    check(obj && obj.size <= limit, obj ? "File too large for this tool." : "File unavailable.");
    return obj;
  }
  async function text(path) {
    const obj = await get(path);
    let content;
    try {
      content = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(
        await obj.arrayBuffer(),
      );
    } catch {
      throw new ToolError("Could not read UTF-8 content.");
    }
    return { content, etag: obj.etag };
  }
  let cached;
  async function files() {
    if (cached) return cached;
    const results = [];
    let cursor;
    do {
      const page = await store.list({ prefix, limit: 1000, cursor });
      for (const obj of page.objects) {
        const path = obj.key.slice(prefix.length);
        if (!path.endsWith("/") && safePath(path)) {
          results.push({ path, size: obj.size, updated: obj.uploaded.toISOString() });
        }
      }
      check(results.length <= 20000, "Vault exceeds the 20,000 file listing limit.");
      cursor = page.truncated ? page.cursor : undefined;
    } while (cursor);
    cached = results;
    return results;
  }
  async function list() {
    return (await files()).filter((f) => visible(f.path));
  }
  async function put(path, data, type, etag) {
    check(visible(path), "Reserved or deleted path. Restore it in Folio first.");
    const name = folded(path);
    for (const f of await files()) {
      const existing = folded(f.path);
      check(
        !(existing === name && f.path !== path) &&
          !existing.startsWith(name + "/") &&
          !name.startsWith(existing + "/"),
        "File or folder name conflicts with an existing path.",
      );
    }
    if (!etag) {
      const dirs = await store.list({ prefix: prefix + path + "/", limit: 1 });
      check(!dirs.objects.length, "Path already belongs to a folder.");
    }
    await verify();
    const onlyIf = new Headers(etag ? { "If-Match": '"' + etag + '"' } : { "If-None-Match": "*" });
    const saved = await store.put(prefix + path, data, { onlyIf, httpMetadata: { contentType: type } });
    check(saved, "Already exists or changed since read. Reload before retrying.");
    // A reset may have retired this namespace while the request was in flight.
    // Only the old generation's late write may be cleaned up, as in WebDAV.
    const after = await store.get(resetKey);
    if ((after ? parseState(await after.json()) : initial) !== generation) {
      await store.delete(prefix + path);
      throw new ToolError("Vault reset during write. Sync before retrying.");
    }
    return saved.etag;
  }
  return { get, text, list, put, verify, visible, generation };
}

export function notePath(path, write = false) {
  check(
    safePath(path) && /\.md$/i.test(path) && (!write || !reserved.test(path)),
    "Use a relative .md path outside Folio's managed folders.",
  );
}

export function replacements(source, edits) {
  const ranges = edits
    .map(({ oldText, newText }, i) => {
      const start = source.indexOf(oldText);
      check(start >= 0, "Edit " + (i + 1) + " did not match.");
      check(
        oldText.length && source.indexOf(oldText, start + 1) === -1,
        "Edit " + (i + 1) + " matched multiple sections. Include more context.",
      );
      return { start, end: start + oldText.length, newText };
    })
    .sort((a, b) => a.start - b.start);
  let offset = 0;
  const chunks = [];
  for (const { start, end, newText } of ranges) {
    check(start >= offset, "Edits overlap. Combine them into one replacement.");
    chunks.push(source.slice(offset, start), newText);
    offset = end;
  }
  chunks.push(source.slice(offset));
  return chunks.join("");
}

export async function writeNote(vault, { path, content, edits, etag }) {
  notePath(path, true);
  let base;
  if (edits) {
    base = await vault.text(path);
    check(!etag || base.etag === etag, "Note changed. Read the latest version.");
    content = replacements(base.content, edits);
  }
  check(
    !content.includes("\0") && !/\p{Cs}/u.test(content) && bytes(content).length <= 16 * MiB,
    "Expected valid Markdown up to 16 MiB.",
  );
  const version = await vault.put(path, content, "text/markdown; charset=utf-8", base?.etag);
  return { path, etag: version, ...(edits ? { replacements: edits.length } : { created: true }) };
}
