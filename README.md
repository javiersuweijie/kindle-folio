# Folio

A handwriting notebook for the **first-generation Kindle Scribe**, **Apple Silicon Macs** and **Windows x64**. Write on a blank page or a PDF, then open your notes in Obsidian. Drawing, reading and editing work offline.

| Handwriting & lasso | PDF annotations | Markdown reader |
|:---:|:---:|:---:|
| [![A handwritten checklist selected with the lasso, ready to move, transcribe or delete](docs/images/ink.png)](docs/images/ink.png) | [![Weekly PDF planner with highlights, check marks and linked tabs](docs/images/pdf.png)](docs/images/pdf.png) | [![A field note with tasks, a table and a link to another note](docs/images/markdown.png)](docs/images/markdown.png) |

*Sample pages captured from Folio’s desktop renderer. Select a screenshot to enlarge it.*

## Get started

[Download Folio from GitHub Releases](https://github.com/javiersuweijie/kindle-folio/releases) · [What changed](CHANGELOG.md)

Choose `Folio-Kindle-Scribe.zip`, `Folio-Mac-M1.zip` or `Folio-Windows-x64.exe`.

- **Kindle Scribe** · [Build, install and recover](docs/INSTALL.md#kindle-scribe). The experimental Kindle build requires a device already able to run Library scriptlets. A stock Kindle cannot launch it.
- **Mac** · [Build the app](docs/INSTALL.md#mac) on an M1 or newer Mac running macOS 13 or later.
- **Windows** · [Install or build](docs/INSTALL.md#windows) on 64-bit Intel or AMD Windows 10 or 11. Open the EXE directly.
- **Sync** · [Set up the optional WebDAV Worker](worker/README.md) to exchange notebooks, Markdown and PDFs through your own private Cloudflare R2 bucket.
- **MCP server** · [Connect an MCP client to your synced library](mcp-worker/README.md) through a separate Cloudflare Worker at `/mcp`. OAuth grants read access by default. Editing notes and uploading PDFs require both enabling writes on the Worker and approving them during sign-in.
- **Updates** · [Set up signed updates and rollback](updates-worker/README.md) through GitHub Releases. On Kindle, [install the 0.12 launcher once over USB](docs/INSTALL.md#install-and-check) to include the session supervisor in future updates. [Migrate an older update Worker](updates-worker/README.md#migrate-existing-worker-users) with one manual upload.

## Finding notebooks

The sidebar keeps **New notebook**, **Today**, **Search Notebooks**, **Starred** and **Open Tasks** above your notebooks. Starred notebooks come first. Swipe up or use the arrows to page through the list. **Settings** stays at the bottom for PDF imports, the Obsidian vault, sync and Trash.

Tap the sync icon beside **…** to set up a connection or sync now. Once enabled, Folio syncs when you open the app, when you return from sleep and about every five minutes while open. If nothing changes, Folio stays quiet. Transfers, conflicts, skipped files and errors still produce a message. Open **… → Ask Folio** for handwriting and AI tools.

## Writing on a page

At 100% the paper fills one Scribe screen. Zoom in to pan or zoom out to see the gray, read-only margin. If an older page extends beyond the edges, use **… → Fit old content to page**. This changes only the current page and supports Undo.

Tap the selected **Pen** again to pick a width and style. Press harder with **Graphite pencil** to shade, write faster with **Fountain pen** to draw finer lines, or layer **Felt marker** strokes to darken them. The highlighter stays on its own button.

### Layers and the lasso

**Back up your library and update all linked Folio apps before upgrading a synced notebook.** Older editors cannot preserve the new layer format. Regular notebooks and PDF annotations keep their existing format.

Open a notebook and choose **… → Upgrade to layers**. Each page keeps its existing content on **Original** and starts with a blank **Ink** layer selected. The upgrade applies to the entire notebook and clears its undo history.

- Tap a thumbnail to choose the layer for drawing, erasing, text and lasso selections. Tap the eye to hide or show it. Hidden layers stay in the editable notebook and sync to other devices. Only visible layers appear in the current Obsidian preview.
- Tap **+** to add a layer to this page. Hold a thumbnail to rename it and tap **Save**, or choose **Delete layer** and confirm. Undo can restore a deleted layer. Each page keeps at least one layer.
- Tap the down arrow to collapse the sidebar. Tap the active layer name to open it again.
- Lasso part of a page and choose **Copy** or **Cut**. Hold a finger still at the destination for about half a second, tap **Paste**, then drag to position the selection. On desktop, hold the right mouse button. The clipboard works across pages and layers during this session. Sleep or closing Folio clears it.

### Text boxes and corrections

Select **T** and tap the page to type, or drag the pen to set a width. Tap existing text with **T** to edit it. Inside a title, text box, or transcription editor, tap to place the cursor. Drag across text to select it, then tap **Delete** or type a replacement. Use **Done** to save the edit.

## Try it

1. **Move some handwriting.** Open *The creative loop*, choose the lasso beside the arrow and draw around a few words. Drag the selection, delete it or choose **Transcribe**. Review and edit the draft before replacing the ink.
2. **Annotate a planner.** Import the [sample PDF](tests/Folio-One-Week.pdf). Tap a linked tab, highlight a line or write on the page. Zoom in to pan. **Reset** returns the page to its original position and scale.
3. **Open the vault.** Choose **File → Show Folio Folder** on Mac or **File → Open Folio folder** on Windows. Open the `notes/` folder as a vault in Obsidian. Markdown indexes embed SVG or PNG previews without a plugin. Use **Open notebook** in Folio to edit the original strokes.
4. **Recover a note.** Long-press a notebook to move it to Trash. Open **Sidebar → Settings → Trash** to restore it within 30 days. With sync enabled, both actions carry over to linked devices.

### Optional handwriting recognition

Open [Setup.html](Setup.html) locally and configure an image-capable model with an HTTPS Chat Completions endpoint. Save `folio.json` in the [Folio data folder](docs/INSTALL.md#data-and-backups). If you already have settings, merge only the `vision` section. Restart Folio.

**Transcribe** sends an image of the selection to your provider. **Ask Folio** sends the page’s full annotation layer and your prompt. Both exclude the underlying PDF. Check the result before replacing handwriting. Provider fees and privacy policies apply.

## Development

Folio shares a Rust editor across an evdev/FBInk driver on Kindle, an AppKit host on macOS and a Win32 host with Windows Ink input on Windows. See [build instructions and local tests](docs/INSTALL.md#local-tests).

[GPL-3.0-or-later](LICENSE) · [Third-party notices](NOTICE.md)
