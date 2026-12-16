# Folio changelog

[Download the latest release](https://github.com/javiersuweijie/kindle-folio/releases/latest) · [Installation and recovery](docs/INSTALL.md)

## 0.10.2 · Pen styles and page boundaries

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
