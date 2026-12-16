import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { WebStandardStreamableHTTPServerTransport } from "@modelcontextprotocol/sdk/server/webStandardStreamableHttp.js";
import { z } from "zod";
import { authenticated, ownerVersion } from "./oauth.js";
import { bookId, MiB, openVault, ToolError, writeNote } from "./vault.js";
import { browse, readNote, recent, scan } from "./notes.js";
import { pageImage, uploadPdf } from "./media.js";

const id = z
  .string()
  .max(96)
  .regex(bookId)
  .describe("Folio ID returned by list_notebooks or list_pdfs.");
const path = z.string().min(4).max(970).describe("Relative vault path ending in .md.");
const offset = z.int().min(0).default(0);
const limit = z.int().min(1).max(20).default(10);
const folder = z
  .string()
  .max(970)
  .optional()
  .describe("Relative folder without leading or trailing slash.");
const cursor = z
  .string()
  .regex(/^\d{1,8}:\d{1,9}$/)
  .optional()
  .describe("Continue with nextCursor until null.");
const page = z.int().min(1).max(20000).describe("One-based page number.");
const text = (message) => ({ type: "text", text: message });

function serverFor(store, canWrite) {
  const server = new McpServer({ name: "folio", version: "1.0.0" });
  function register(name, description, fields, run, write = false) {
    if (write && !canWrite) return;
    server.registerTool(
      name,
      {
        description,
        inputSchema: z.strictObject(fields),
        annotations: {
          readOnlyHint: !write,
          destructiveHint: name === "edit_note",
          idempotentHint: !write,
          openWorldHint: false,
        },
      },
      async (args) => {
        try {
          const vault = await openVault(store);
          const result = await run(vault, args);
          await vault.verify();
          const data = result.image ? result.meta : result;
          const content = [text(JSON.stringify(data))];
          if (result.image) content.push(result.image);
          return { content, structuredContent: data };
        } catch (err) {
          const message =
            err instanceof ToolError
              ? err.message
              : "Unable to read or update this vault. Check sync and retry.";
          return { isError: true, content: [text(message)] };
        }
      },
    );
  }
  register(
    "list_notebooks",
    "Browse notebooks, notebook folders and Markdown paths. Use folder to filter. Follow nextOffset for each collection, even for empty filtered batches.",
    { folder, offset, limit },
    browse,
  );
  register(
    "search_notes",
    "Find case-insensitive literal text in Markdown, saved transcripts and notebook indexes. Follow nextCursor even for empty batches.",
    { query: z.string().trim().min(1).max(256), folder, cursor, limit },
    scan,
  );
  register(
    "read_note",
    "Read Markdown in chunks and return its etag. Use nextOffset to continue.",
    { path, offset, limit: z.int().min(1).max(64000).default(16000) },
    readNote,
  );
  register("get_notebook_page", "Read a synced notebook page as a PNG image.", { id, page }, (v, a) =>
    pageImage(v, a, false),
  );
  register(
    "list_pdfs",
    "List synced PDF notebooks with IDs and annotated page numbers. Loose PDF attachments appear separately.",
    { offset, limit },
    (v, a) => browse(v, a, true),
  );
  register(
    "get_pdf_with_annotations",
    "Read one annotated PDF page as PNG with the original background. Omit page for the first mark. Follow nextPage.",
    { id, page: page.optional() },
    (v, a) => pageImage(v, a, true),
  );
  register(
    "get_recent_changes",
    "List notes and notebooks by latest synced update, newest first. Optional inclusive ISO timestamp.",
    { since: z.iso.datetime({ offset: true }).optional(), offset, limit },
    recent,
  );
  register(
    "list_tasks",
    "Find unchecked Markdown tasks, including notebook tasks. Follow nextCursor even for empty batches.",
    { folder, cursor, limit },
    scan,
  );
  register(
    "create_note",
    "Create a new Markdown file. Existing files and Folio-managed folders are protected.",
    { path, content: z.string().max(MiB) },
    writeNote,
    true,
  );
  register(
    "edit_note",
    "Apply all literal replacements atomically against the original note. Each oldText must occur exactly once. No overlaps. Supply the etag from read_note to reject stale edits.",
    {
      path,
      etag: z.string().min(1).max(128).optional(),
      edits: z
        .array(z.strictObject({ oldText: z.string().min(1).max(64000), newText: z.string().max(64000) }))
        .min(1)
        .max(50),
    },
    writeNote,
    true,
  );
  register(
    "upload_pdf",
    "Import an unencrypted PDF as an editable Folio notebook. Use standard base64 file bytes, up to 8 MiB decoded. Enable PDF sync in Folio.",
    {
      filename: z
        .string()
        .min(5)
        .max(150)
        .regex(/\.pdf$/i),
      base64: z.string().min(8).max(11184812),
    },
    uploadPdf,
    true,
  );
  return server;
}

export default authenticated({
  async fetch(req, env, ctx) {
    const url = new URL(req.url);
    if (url.pathname !== "/mcp") return new Response(null, { status: 404 });
    if (
      (req.headers.has("Origin") && req.headers.get("Origin") !== url.origin) ||
      ctx.props?.owner !== (await ownerVersion(env)) ||
      !ctx.auth.scope.includes("folio:read")
    )
      return new Response("Access denied. Reconnect to Folio.", { status: 403 });
    if (req.method !== "POST") return new Response(null, { status: 405, headers: { Allow: "POST" } });
    const write =
      env.ALLOW_WRITES === "true" && ctx.props.write && ctx.auth.scope.includes("folio:write");
    const server = serverFor(env.NOTES, write);
    const transport = new WebStandardStreamableHTTPServerTransport({
      sessionIdGenerator: undefined,
      enableJsonResponse: true,
      maxRequestBodySize: 12 * MiB,
    });
    await server.connect(transport);
    const response = await transport.handleRequest(req);
    response.headers.set("Cache-Control", "private, no-store");
    return response;
  },
});
