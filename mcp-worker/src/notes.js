import { check, info, MiB, notePath, safePath } from "./vault.js";

function under(file, folder) {
  return !folder || file.path.startsWith(folder + "/");
}

function markdown(files, folder) {
  check(!folder || safePath(folder), "Use a relative folder path without trailing slash.");
  return files.filter((f) => /\.md$/i.test(f.path) && under(f, folder));
}

export function catalog(files) {
  const books = new Map();
  for (const file of files) {
    const { id, title, part, page } = info(file.path);
    if (!id) continue;
    const book = books.get(id) ?? { id, previews: new Map() };
    if (title) Object.assign(book, { title, path: file.path });
    if (part) book[part] = file.path;
    if (page && !page.includes("_")) {
      const n = Number(page);
      const old = book.previews.get(n);
      if (!old || old.updated < file.updated) book.previews.set(n, file);
    }
    if (!book.updated || book.updated < file.updated) book.updated = file.updated;
    books.set(id, book);
  }
  return books;
}

export async function loadBook(vault, book) {
  if (!book?.folio) return null;
  const data = await (await vault.get(book.folio)).json();
  check(
    data.id === book.id &&
      Array.isArray(data.pages) &&
      data.pages.length > 0 &&
      data.pages.length <= 20000,
    "Invalid notebook companion.",
  );
  return data;
}

export function hasVisibleInk(page) {
  return (!page.hidden && page.items?.length > 0) ||
    (Array.isArray(page.layers) && page.layers.some((layer) => !layer.hidden && layer.items?.length > 0));
}

function pageOf(items, offset, limit) {
  return {
    items: items.slice(offset, offset + limit),
    total: items.length,
    nextOffset: offset + limit < items.length ? offset + limit : null,
  };
}

export async function browse(vault, { folder, offset, limit }, pdfOnly = false) {
  const files = await vault.list();
  const books = [...catalog(files).values()].filter((b) => (pdfOnly ? b.pdf : b.path || b.folio));
  const page = pageOf(books, offset, limit);
  const items = [];
  const logicalFolders = new Set();
  for (const book of page.items) {
    const data = await loadBook(vault, book);
    if (data?.folder) logicalFolders.add(data.folder);
    if (folder && data?.folder !== folder) continue;
    const annotatedPages = data
      ? data.pages.flatMap((p, i) => (hasVisibleInk(p) && (!pdfOnly || p.pdf != null) ? [i + 1] : []))
      : [...book.previews.keys()];
    items.push({
      id: book.id,
      title: data?.title || book.title || book.id,
      folder: data?.folder,
      path: book.path,
      updated: book.updated,
      type: book.pdf ? "pdf" : "notebook",
      pages: data?.pages.length,
      annotatedPages: annotatedPages.slice(0, 100),
      annotatedCount: annotatedPages.length,
      ...(book.pdf && { original: book.pdf, complete: Boolean(data?.pdf) }),
    });
  }
  if (pdfOnly) {
    const attachments = files.filter((f) => /\.pdf$/i.test(f.path) && !info(f.path).id);
    return { ...page, items, attachments: pageOf(attachments, offset, limit) };
  }
  const paths = markdown(files, folder).filter((f) => !info(f.path).id);
  const base = folder ? folder.length + 1 : 0;
  const folders = new Set(),
    direct = [];
  for (const f of paths) {
    const child = f.path.slice(base);
    if (child.includes("/")) folders.add(f.path.slice(0, base + child.indexOf("/")));
    else direct.push(f.path);
  }
  // Folio's logical notebook folders and Obsidian's Markdown tree are independent.
  return {
    items,
    scanned: page.items.length,
    nextOffset: page.nextOffset,
    notebookFolders: [...logicalFolders],
    folder: folder || "",
    folders: pageOf([...folders], offset, limit),
    notes: pageOf(direct, offset, limit),
  };
}

export async function readNote(vault, { path, offset, limit }) {
  notePath(path);
  const { content, etag } = await vault.text(path);
  check(offset <= content.length, "Offset past end of note.");
  let end = Math.min(offset + limit, content.length);
  if (/[\uD800-\uDBFF]/.test(content[end - 1])) end++;
  return {
    path,
    etag,
    content: content.slice(offset, end),
    nextOffset: end < content.length ? end : null,
  };
}

export async function recent(vault, { since, offset, limit }) {
  const files = await vault.list();
  const events = files
    .filter((f) => /\.(md|pdf)$/i.test(f.path) && !info(f.path).id)
    .map((f) => ({ type: /\.md$/i.test(f.path) ? "note" : "attachment", ...f }));
  for (const { id, pdf, title, path, updated } of catalog(files).values()) {
    events.push({ id, type: pdf ? "pdf" : "notebook", title, path, updated });
  }
  const min = since ? Date.parse(since) : 0;
  return pageOf(
    events
      .filter((f) => Date.parse(f.updated) >= min)
      .sort((a, b) => b.updated.localeCompare(a.updated)),
    offset,
    limit,
  );
}

// File and line offsets let sparse searches resume even after a page with no hits.
export async function scan(vault, { folder, query, cursor = "0:0", limit }) {
  const files = markdown(await vault.list(), folder);
  const [first, skip] = cursor.split(":").map(Number);
  const items = [];
  const needle = query?.toLowerCase();
  let size = 0;
  for (let n = first; n < files.length; n++) {
    const { path, size: length } = files[n];
    if (n - first >= 25 || (n > first && size + length > 4 * MiB)) {
      return { items, nextCursor: n + ":0" };
    }
    size += length;
    const { content } = await vault.text(path);
    let fence = "",
      lineNo = 0;
    for (const match of content.matchAll(/^([^\r\n]*)/gm)) {
      // CRLF also matches after CR. Count the complete pair once.
      if (match.index && content[match.index - 1] === "\r" && content[match.index] === "\n") continue;
      lineNo++;
      const line = match[1];
      const marker = /^\s*([~\x60]{3,})/.exec(line)?.[1];
      if (marker) {
        if (!fence) fence = marker;
        else if (marker.startsWith(fence)) fence = "";
      }
      if (n === first && lineNo <= skip) continue;
      let text;
      if (needle) {
        const at = line.toLowerCase().indexOf(needle);
        if (at < 0) continue;
        text = line.slice(Math.max(0, at - 120), at + needle.length + 160);
      } else {
        if (fence) continue;
        const task = /^\s*(?:>\s*)*(?:[-*+]|\d+[.)])\s+\[ \]\s+(.+)$/.exec(line);
        if (!task) continue;
        text = task[1].trim().slice(0, 500);
      }
      items.push({ path, line: lineNo, text });
      if (items.length === limit) return { items, nextCursor: n + ":" + lineNo };
    }
  }
  return { items, nextCursor: null };
}
