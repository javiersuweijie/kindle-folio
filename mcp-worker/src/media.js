import { Buffer } from "node:buffer";
import { initWasm, Resvg } from "@resvg/resvg-wasm";
import wasm from "@resvg/resvg-wasm/index_bg.wasm";
import { PDFDocument } from "pdf-lib";
import { ToolError, bytes, check, MiB } from "./vault.js";
import { catalog, hasVisibleInk, loadBook } from "./notes.js";

let ready;
async function raster(svg) {
  ready ??= initWasm(wasm);
  await ready;
  // Native Folio SVGs are path-only. Discard the duplicate editable stroke JSON.
  const drawing = svg.split("<desc", 1)[0].replace(/<\/svg>\s*$/, "");
  check(
    !/<(?!svg\b|rect\b|path\b|\/?g\b)|(?:href|url\s*\(|style=)/i.test(drawing),
    "Unsupported SVG preview. Open the page in Folio.",
  );
  const renderer = new Resvg(drawing + "</svg>", {
    background: "white",
    fitTo: { mode: "width", value: 1116 },
  });
  try {
    check(renderer.height > 0 && renderer.height <= 2200, "Unsupported page dimensions.");
    const image = renderer.render();
    try {
      return image.asPng();
    } finally {
      image.free();
    }
  } finally {
    renderer.free();
  }
}

async function sha(data) {
  return Buffer.from(await crypto.subtle.digest("SHA-256", data)).toString("hex");
}

export async function pageImage(vault, { id, page }, pdf) {
  const book = catalog(await vault.list()).get(id);
  check(book && (!pdf || book.pdf), "Notebook or PDF not found.");
  const data = await loadBook(vault, book);
  if (pdf) check(data?.pdf, "PDF companion is still syncing.");
  let annotated;
  if (pdf) {
    annotated = data.pages.flatMap((p, i) => (p.pdf === i && p.items.length ? [i + 1] : []));
    if (!page && !annotated.length) return { id, title: data.title, annotatedPages: [] };
    page ??= annotated[0];
    check(annotated.includes(page), "No synced annotation on that PDF page.");
  }
  const source = data?.pages[page - 1];
  check(!data || source, "Page number out of range.");
  const stem = "Ink/HTMD_" + id + "_" + page;
  let png;
  if (source && !hasVisibleInk(source)) {
    check(source.pdf == null, "Unmarked PDF pages have no synced preview.");
    png = await raster('<svg xmlns="http://www.w3.org/2000/svg" width="744" height="992"></svg>');
  } else {
    // A re-render can leave an old .svg next to a current .png (or vice versa).
    const path = data
      ? [stem + ".png", stem + ".svg"].find((p) => data.folio_assets?.[p])
      : book.previews.get(page)?.path;
    check(path && (!pdf || path.endsWith(".png")), "Page preview unavailable. Finish syncing in Folio.");
    const raw = new Uint8Array(await (await vault.get(path, 8 * MiB)).arrayBuffer());
    const expected = data?.folio_assets?.[path]?.[0];
    if (expected)
      check((await sha(raw)) === expected, "Preview and notebook versions differ. Sync again.");
    png = path.endsWith(".svg") ? await raster(new TextDecoder().decode(raw)) : raw;
  }
  check(Buffer.from(png.subarray(0, 8)).toString("hex") === "89504e470d0a1a0a", "Invalid PNG preview.");
  const meta = {
    id,
    title: data?.title || book.title,
    page,
    pages: data?.pages.length,
    ...(pdf && { nextPage: annotated.find((n) => n > page) ?? null, annotatedCount: annotated.length }),
  };
  return {
    meta,
    image: { type: "image", mimeType: "image/png", data: Buffer.from(png).toString("base64") },
  };
}

export async function uploadPdf(vault, { filename, base64 }) {
  const title = filename.replace(/\.pdf$/i, "").trim();
  check(
    title && !/[\\/:*?"<>|\p{Cc}\p{Cs}#\[\]^]/u.test(title) && bytes(title).length <= 140,
    "Use a short PDF filename without folders or Markdown punctuation.",
  );
  check(
    base64.length % 4 === 0 && /^[a-zA-Z0-9+/]+={0,2}$/.test(base64),
    "Expected standard base64 PDF bytes.",
  );
  const raw = Buffer.from(base64, "base64");
  check(
    raw.length <= 8 * MiB &&
      raw.subarray(0, 5).toString() === "%PDF-" &&
      raw.subarray(-2048).includes("%%EOF"),
    "Expected a complete PDF of at most 8 MiB.",
  );
  let count;
  try {
    const pdf = await PDFDocument.load(raw, { updateMetadata: false, throwOnInvalidObject: true });
    count = pdf.getPageCount();
  } catch {
    throw new ToolError("Unable to open PDF. Use a valid, unencrypted document.");
  }
  check(count > 0 && count <= 20000, "Expected 1 to 20,000 pages.");
  const sum = await sha(raw);
  // Stable per upload so a retry after an interrupted import cannot create duplicates.
  const id = sum.slice(0, 12) + "-" + sum.slice(12, 20) + "-" + sum.slice(20, 32);
  const original = "FolioPDF/" + id + ".pdf";
  const layer = "FolioPDF/" + id + ".folio";
  const path = "Notebooks/" + title + " · " + id + ".md";
  const content = "# " + title + "\n\n[Open original PDF](Original.pdf)\n\n";
  const files = await vault.list();
  const prior = catalog(files).get(id);
  check(!prior?.folio && (!prior?.path || prior.path === path), "Already imported. Use list_pdfs.");
  const book = {
    demo: false,
    id,
    title,
    folder: "PDFs",
    paper: "dots",
    star: false,
    links: [],
    pages: Array.from({ length: count }, (_, pdf) => ({ pdf, items: [] })),
    pos: 0,
    pdf: sum.slice(0, 24) + ".pdf",
    updated: Date.now(),
    folio_assets: { [path]: [await sha(bytes(content)), null] },
  };
  // The app installs only a matching original and companion. Publish the
  // companion last. A retry may reuse identical earlier parts, never edit them.
  if (prior?.pdf) {
    const file = await vault.get(original, 8 * MiB);
    check((await sha(await file.arrayBuffer())) === sum, "An unrelated PDF already exists.");
  } else {
    await vault.put(original, raw, "application/pdf");
  }
  if (prior?.path) {
    check((await vault.text(path)).content === content, "Notebook index changed. Check Folio.");
  } else {
    await vault.put(path, content, "text/markdown; charset=utf-8");
  }
  await vault.put(layer, JSON.stringify(book), "application/json");
  return { id, title, pages: count, path, original, created: true };
}
