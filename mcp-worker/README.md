# Folio MCP

A standalone Cloudflare Worker for connecting an MCP client to a synced Folio library. It uses Streamable HTTP at `/mcp` with OAuth and PKCE. The Kindle and Mac keep their existing WebDAV settings.

**The two Workers share the same private R2 data.** The separate deployment protects the sync service from code changes. Approved MCP writes go into the real vault and reach linked devices on sync. Keep an independent backup. Start with read-only access or a test bucket.

## Upgrade an existing Worker to 1.0.2

If you see **Use the authorization form** after pressing Connect, the old consent page could cause the browser to omit the expected origin. Folio rejected that request before checking the key. Version 1.0.2 fixes the browser submission and keeps the origin check.

1. Copy your existing MCP Worker's `wrangler.toml` into the extracted 1.0.2 directory, replacing the example. Check the Worker name, R2 bucket, OAuth KV namespace and write setting against the existing deployment. Keep the current `MCP_OWNER_KEY`.
2. In Terminal, open the 1.0.2 directory and run the following with Node.js 24.

   ```sh
   npm ci
   npm test
   npx wrangler whoami
   npm run deploy
   ```

   Confirm you have the right account before deploying. If signed out, run `npx wrangler login` first.
3. Close the previous consent page and start a new connection in the plugin using the same HTTPS URL ending in `/mcp`. Enter the key only on your Worker’s consent page. Approve read-only access first and try listing notebooks.

## Deploy from a Mac

Use Node.js 24 LTS. Open Terminal in the folder containing this README and the **folio-mcp** `wrangler.toml`.

1. Check that `name = "folio-mcp"` is unused in your Cloudflare account. Set `bucket_name` to the same private bucket your Folio sync Worker uses. Keep `NOTES` as the binding. Leave `ALLOW_WRITES = "false"` for the first test.
2. Install, test and check the selected Cloudflare account.

   ```sh
   npm ci
   npm test
   npx wrangler login
   npx wrangler whoami
   npx wrangler r2 bucket list
   ```

3. Deploy the new Worker. Wrangler provisions a separate KV namespace for OAuth. Keep its binding on subsequent deployments. Save a unique, random 32-byte owner key in a password manager. Generate one with `openssl rand -hex 32` if needed. Paste it only at the secret prompt and on your own Worker's consent page.

   ```sh
   npm run deploy
   npx wrangler secret put MCP_OWNER_KEY
   ```

   The Worker refuses requests until the key is set. Keep the WebDAV password, R2 keys and Cloudflare account credentials out of MCP clients. Cloudflare usage charges may apply.

4. In a remote MCP client that supports OAuth, add the URL Wrangler printed with `/mcp` appended, for example `https://folio-mcp.your-name.workers.dev/mcp`. Verify the consent page's hostname and client destination. Enter the owner key there. Try **List my notebooks and show me my open tasks**.
5. To enable all 11 tools, change `ALLOW_WRITES` to `"true"`, run `npm run deploy` again, then reconnect the client and check the write permission box. Existing read grants stay read-only. Use **… → Sync now** in Folio to see changes immediately.

## If a plugin cannot discover OAuth settings

Use the production HTTPS URL ending in `/mcp` and choose automatic OAuth discovery. Leave optional client credentials blank. Only enter the owner key on the Folio consent page at your Worker’s hostname.

Open `https://folio-mcp.your-name.workers.dev/.well-known/oauth-protected-resource/mcp` in a browser with your actual hostname. Expect JSON with your exact MCP URL under `resource`. The same host’s `/.well-known/oauth-authorization-server` should also return JSON. An unsigned request to `/mcp` should return 401 with a sign-in challenge.

If these return 503, open **Cloudflare → Workers & Pages → folio-mcp** and check the production deployment.

- **Settings → Variables and Secrets** should contain a secret named `MCP_OWNER_KEY` with at least 32 characters. If missing or too short, generate a fresh value with `openssl rand -hex 32` and save it privately. Replacing a valid key revokes existing connections.
- **Bindings** should contain `NOTES` pointing to your existing private Folio R2 bucket and `OAUTH_KV` pointing to this Worker’s dedicated KV namespace.

Save and deploy the corrected settings, then retry discovery. Version 1.0.1 and later identify the failed settings in the 503 response. Version 1.0.0 gives the same message for all three.

## Tools

| Name | Inputs and behavior |
| --- | --- |
| `list_notebooks` | Shows notebook IDs, logical folders, Markdown subfolders and paths. Optional `folder` such as `Ideas`. |
| `search_notes` | Literal, case-insensitive `query` in Markdown, saved transcripts and generated notebook indexes. Optional `folder`. |
| `read_note` | Read a Markdown `path` in chunks. Returns an `etag` for editing. |
| `get_notebook_page` | Supply notebook `id` and one-based `page` for a PNG. |
| `list_pdfs` | Lists PDF notebooks and annotated page numbers. Loose PDF attachments are listed separately. |
| `get_pdf_with_annotations` | Supply PDF notebook `id` and optionally `page`. Returns a marked page with its PDF background as PNG. Follow `nextPage` for more. |
| `get_recent_changes` | Latest sync times, newest first. Optional ISO 8601 `since`. |
| `list_tasks` | Outstanding Markdown checkboxes. Optional `folder`. |
| `create_note` | Create a new relative `.md` `path` with `content`. |
| `edit_note` | Supply `path`, `edits` and optionally the last read `etag`. |
| `upload_pdf` | Supply `filename` and standard `base64` bytes, or use the command below. |

Follow each collection's `nextOffset` using `offset`. Search and tasks use `nextCursor` and `cursor`. Continue until null, including through empty batches. Read a note again if it changes during paging.

### Safe edits

```json
{
  "path": "Ideas/Meeting.md",
  "edits": [
    {"oldText": "## Next week", "newText": "## This week"},
    {"oldText": "- [ ] Review budget", "newText": "- [x] Review budget"}
  ]
}
```

Each exact, case-sensitive match must occur once in the original. A missing, repeated or overlapping match rejects the entire batch. One conditional R2 write protects against changes during the edit. Supply the `etag` from `read_note` to guard the time since you last read it. Use Folio to edit generated notebook pages. MCP cannot delete, empty Trash or reset the library.

### Upload a PDF from disk

```sh
npm run upload -- https://folio-mcp.your-name.workers.dev/mcp "My planner.pdf"
```

Open the printed link on the same computer and approve writing. The command uses the MCP client SDK and retains its credentials only in memory. Turn on **Sidebar → Settings → Sync & services → Sync imported PDFs** on receiving devices. The Worker writes the immutable original, Markdown index and editable companion in that order. If interrupted, retry with the same file and filename. An already completed upload is refused.

### Limits and recovery

- This version targets Folio 0.9 and the 0.6 WebDAV format. It follows the active vault generation and hides trashed files. It has no background jobs. Search covers text already saved in the vault. Raw handwriting needs transcription first.
- The Worker scans up to 20,000 files and reads up to 25 text files per search batch. Uploads support unencrypted PDFs up to 8 MiB and 20,000 pages. Preview files are limited to 8 MiB. Complex documents may hit Workers CPU or memory limits. Use Folio's native importer for larger files.
- Set `ALLOW_WRITES = "false"` and redeploy to block MCP writes. Rotate `MCP_OWNER_KEY` to invalidate prior connections. To remove MCP, delete only the **folio-mcp** Worker and its dedicated OAuth KV namespace. Keep the private R2 bucket and the **folio-sync** Worker.
- Tests run in Miniflare with local storage. To include a real Folio engine round trip, set `FOLIO_BIN` to a locally built desktop engine executable when running `npm test`. No live vault or Cloudflare login is needed for tests.

[GPL-3.0-or-later](https://github.com/javiersuweijie/kindle-folio/blob/main/LICENSE)
