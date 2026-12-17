# Folio changelog

[Download the latest release](https://github.com/javiersuweijie/kindle-folio/releases/latest) · [Installation and recovery](docs/INSTALL.md)

## 0.11.1 · Faster PDF turns and a cleaner exit

- **PDFs** — Folio prepares the next and previous pages while you read. Annotations are drawn separately so edits stay current. A distant jump or a page that is still rendering can take longer.
- **Software updates** — When an update is ready, tap **Close Folio** and open it again to try the new version. Close the trial normally to keep it. You can still cancel a pending update.
- **Kindle Home** — After releasing the pen and touch screen and restoring the native interface, Folio asks the Kindle to redraw Home. It skips this request during sleep, wake and lock transitions.

**Kindle owners** — [Replace the USB launcher once](docs/INSTALL.md#install-and-check) to get the Home fix. In-app updates replace the editor only. Keep your existing `folio/` folder.

## 0.11.0 · Folio for Windows

- Open **Folio-Windows-x64.exe** on a Windows 10 or 11 x64 PC. Write with a pressure-sensitive Windows Ink pen or draw with a mouse.
- Press **Ctrl+N** for a notebook or **Ctrl+O** for a PDF. Use the same WebDAV settings as your Kindle or Mac to sync notebooks, Markdown and PDF annotations.
- Find your library under **File → Open Folio folder**. Open its `notes` folder in Obsidian.
- Use **File → Software updates** for signed updates and rollback. [Read the Windows guide](docs/INSTALL.md#windows).

## [0.10.4](https://github.com/javiersuweijie/kindle-folio/releases/tag/v0.10.4) · Smoother felt marker

[Compare the same strokes in both Kindle builds under ARM emulation](docs/images/felt.png)

- Shade back and forth with **Felt marker**. A return stroke now covers the rounded end, so the start of a fill stays the same shade as the middle.
- Small pen movements no longer leave dark ridges along the edge. Cross a line or lift the pen and draw over it to build a darker shade.
- Existing felt strokes use the new rendering when you open a page. Folio refreshes its Obsidian previews and keeps any previews you edited yourself.

## [0.10.3](https://github.com/javiersuweijie/kindle-folio/releases/tag/v0.10.3) · Text boxes and pen selection

### Create or edit a text box

Select **T** and tap the page to type. A small movement as you lift the pen no longer cancels the tap. Finger taps work too.

- Drag the pen horizontally in either direction to set the box width. The height grows as you type.
- With **T** active, tap a word in an existing box to edit it at that position. Tap **Done** to save.

### Correct a title or transcription

- While editing, tap between characters to move the cursor. Drag in either direction to highlight a word, sentence, or several lines. Selected text appears white on black.
- Tap **Delete** to remove the selection, or type or paste to replace it. Tap elsewhere in the field to cancel the selection.
- Use **Select all** to replace an entire field. For a long transcript, use **PgUp** and **PgDn** to move through the draft.
- In the transcription preview, choose **Edit** to make corrections. **Done** returns to the preview. The handwriting stays in place until you choose **Replace ink**.

## [0.10.2](https://github.com/javiersuweijie/kindle-folio/releases/tag/v0.10.2) · Pen styles and page boundaries

### Write and sketch

[See the pen styles side by side](docs/images/pens.png)

Tap the active **Pen** again to change the style or width. Folio remembers both on this device.

| Tool | How it feels |
| --- | --- |
| Pen | The original solid ink for everyday notes. |
| Graphite pencil | Light pressure leaves a grainy line. Press harder for a darker, broader stroke. |
| Fountain pen | Slow down for broad strokes and speed up for fine lines. The nib also responds to direction and pressure. |
| Felt marker | Lay down a translucent stroke. Cross it or draw over it again to build a darker shade. |

Pages that use the new pens appear as PNG previews in Obsidian. Open the notebook in Folio to edit the original strokes. Update both devices before editing these pages on another device. Older editors can lose the new styles when saving.

### Stay on the page

- At 100%, a notebook page fills one Scribe screen. Zoom out to see the paper surrounded by a gray margin. Zoom in to pan.
- Ink stops at the edge and resumes when the pen comes back onto the paper. Undo removes the whole gesture.
- If an older page has hidden content, open **… → Fit old content to page**. Folio moves or scales that page’s contents to fit. You can undo the change.

### Downloads

The two installers and signed in-app update files keep their existing names. The R2 migration ZIP is no longer bundled. [Migration instructions](updates-worker/README.md#migrate-existing-worker-users) are still available for older installations. Notebook and PDF sync are unchanged.

## [0.10.1](https://github.com/javiersuweijie/kindle-folio/releases/tag/v0.10.1) · Signed updates from GitHub

- Choose **Sidebar → Sync & services → Software updates** to check GitHub Releases for a signed editor update.
- Your update key, release channel and rollback options carry over.
- If your 0.10.0 update server has no newer release, install the appropriate ZIP once. Keep the existing data folder and `updates/trust.json`.

## 0.10.0 · In-app updates

- Check for signed editor updates through a private update Worker, choose a release channel and roll back to the previous editor.
