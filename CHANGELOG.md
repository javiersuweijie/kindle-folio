# Folio changelog

[Download the latest release](https://github.com/javiersuweijie/kindle-folio/releases/latest) · [Installation and recovery](docs/INSTALL.md)

## 0.13.0 · Layers, lasso clipboard and Scribe sleep

- **Sketch in layers** — Back up your library and update every linked Folio app first. Choose **… → Upgrade to layers** to keep each page on **Original** and add an empty **Ink** layer. Draw and erase on the active layer. Tap the eye to hide a layer or hold its thumbnail to rename or delete it.
- **Copy or move ink** — Lasso a selection, choose **Copy** or **Cut**, then hold a finger where you want it and tap **Paste**. You can paste on another page or layer.
- **Pan and zoom on Scribe** — A screen-sized preview keeps notebooks and PDFs responsive while you move. Full detail returns when you stop.
- **Sleep and wake** — A first-generation Scribe running firmware 5.20.2.0.1 without a PIN can now show **Sleeping** over the page and return to Folio on wake. To keep the page private, turn off **Settings → Show page during sleep**. [Sleep and wake details](docs/INSTALL.md#sleep-and-wake)

**Coming from the beta?** Select **Stable** in **Settings → Sync & services → Software updates**, then check for updates. On Kindle, close Folio after installation, reopen it and choose **… → Close Folio** once to confirm the update.

## 0.13.0-beta.2 · Scribe sleep on firmware 5.20.2.0.1

- **Sleep and wake** — The first-generation Scribe can now use the Sleeping card and automatic return on firmware 5.20.2.0.1. Beta 1 treated that firmware as unsupported. Other unrecognized firmware stays in compatibility mode.
- **Diagnostics** — The log reports hardware detection, firmware, UI suppression, sleep card availability and automatic return separately. A missing screensaver service can leave the wallpaper visible while still allowing Folio to reopen.
- **Testing** — After installing in the app, reopen Folio and use **… → Close Folio** once to confirm the update before testing sleep. [Device checks and privacy settings](docs/INSTALL.md#sleep-and-wake). A tester confirmed the Sleeping card and return to Folio on a first-generation Scribe running 5.20.2.0.1 without a PIN.

## 0.13.0-beta.1 · Layers, lasso clipboard and Kindle sleep

- **Sketch in layers** — Choose **… → Upgrade to layers**. Draw and erase on the active layer, hide a draft or hold a thumbnail to rename or delete it. Back up your library and update every linked device first.
- **Reuse handwriting** — Lasso a selection and choose **Copy** or **Cut**. Hold a finger where you want it, tap **Paste** and drag it into place.
- **Pan and zoom on Scribe** — Folio uses a single screen-sized preview while you move around a notebook or PDF. It redraws from the originals when you lift or stop zooming.
- **Keep the Sleeping message visible** — Folio watches for the physical button as well as Kindle’s sleep event. On supported Scribes without a PIN it checks for two late wallpaper redraws. [See privacy and device checks](docs/INSTALL.md#sleep-and-wake).

## 0.12.4 · A quieter sleep screen on Kindle

- **See where you left off** — When a supported Scribe without a PIN goes to sleep, Folio shows a small **Sleeping** message over your notebook or PDF. Open menus and text editors get a plain background.
- **Keep notes private** — The page is visible to anyone nearby by default. Turn off **Settings → Show page during sleep** to keep the Kindle wallpaper and still return to Folio on wake.
- **Native sleep and unlock** — Kindle still controls sleep. Folio leaves the screen to Kindle when it detects a PIN, a quick wake or an unrecognized screensaver. [Check compatibility and recovery](docs/INSTALL.md#sleep-and-wake).

## 0.12.3 · Smoother lasso moves

- **Drag with the pen or a finger** — The Scribe shows a live black-and-white preview, then restores grayscale when you lift. If the display falls behind, Folio shows the latest position as soon as it can.
- **Busy notebooks and PDFs** — Folio prepares the selected ink separately from the page. You can move it without redrawing every stroke or the PDF at every step. Lift to place it precisely. One Undo restores the original strokes.

## 0.12.2 · Sync on launch and wake

- **Open Folio or wake your device** — With sync enabled, Folio checks for changes as soon as your page is ready. On Kindle this happens when Folio returns to the screen. The usual five-minute schedule continues while the app is open.
- **While Wi-Fi reconnects** — Folio retries connection failures in the background. Sign-in errors appear immediately. You can keep writing while the sync runs.
- **Quiet when up to date** — An unchanged library shows no message. Paused sync stays paused, and Kindle safe mode skips automatic sync.

## 0.12.1 · Returning to Folio after sleep

- **Quick wake** — Folio listens for sleep and wake together, including while it saves the page and releases the screen. This covers quick power-button presses and cover close/open events.
- **Slow wake** — Folio allows up to six seconds for the power service to settle after a wake event. It checks the display, input and PIN policy before reopening the page. A background system wake leaves the Kindle in control.
- **Diagnostics** — If you wake to Home, check `folio/last-wake.log`. The last result survives a manual reopen. [See wake checks and recovery](docs/INSTALL.md#sleep-and-wake).

The 0.12.0 USB launcher supports this update through **Settings → Sync & services → Software updates** once the signed release is available.

## 0.12.0 · Signed Kindle launcher updates

- **One USB install** — [Replace `documents/Folio 2.sh`](docs/INSTALL.md#install-and-check) and keep your existing `folio/` folder. Check for **Kindle Scribe · Runtime updates** in Software updates.
- **Future updates** — The editor, pen and display driver, Kindle UI controls, sleep and wake, and Home redraw can now update together. Older launchers continue to receive editor updates.
- **Recovery** — A separate watchdog checks the supervisor. Close the trial normally to keep the new version. A failed trial returns to the previous version on the next launch. An empty [`folio/safe-mode` file](docs/INSTALL.md#recovery-and-removal) starts the USB recovery copy.

## 0.11.2 · Starred notebooks, quiet sync and Kindle wake

- **Sidebar** — Starred notebooks appear above the rest. Nine notebooks fit on each page. The five shortcuts and **Settings** stay in place as you browse.
- **Settings** — Open the bottom row of the sidebar for **PDFs & imports**, **Obsidian vault**, **Sync & services** and **Trash**.
- **Sync** — Tap the sync icon beside **…**. A sync with no changes finishes quietly. Folio still reports transfers, conflicts, skipped files and failures. Find **Ask Folio** under **…**.
- **Kindle sleep** — Folio can return to your page and zoom after a confirmed wake on supported Scribes without a PIN. With a PIN or an uncertain wake, unlock normally and reopen Folio yourself.

**Kindle owners** — [Replace the USB launcher once](docs/INSTALL.md#install-and-check) for automatic return. Create `folio/wake-resume-off` to keep manual reopening.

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
