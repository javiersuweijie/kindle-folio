# Build and install Folio

Back up your [data folder](#data-and-backups) before updating. From [GitHub Releases](https://github.com/javiersuweijie/kindle-folio/releases), extract `Folio-Kindle-Scribe.zip` and copy `documents/Folio 2.sh` into the Kindle’s `documents/` folder, or extract `Folio-Mac-M1.zip` and move the entire app into Applications. On Windows, download and run `Folio-Windows-x64.exe`. Keep an existing `updates/trust.json` in place. See [signed updates and recovery](../updates-worker/README.md) for in-app updates.

For source builds, run commands from the repository root with a current stable Rust toolchain installed through rustup.

## Kindle Scribe

Target hardware is the original monochrome Scribe (1860 × 2480) in portrait with the wide margin on the left. It must already support native Library scriptlets.

> [!WARNING]
> Folio takes direct control of the display and input devices. On supported firmware it temporarily pauses selected Kindle UI processes. The supervisor attempts to restore them on exit or failure. A freeze, missed input or lost work is possible. Simulated tests cannot verify your firmware, power button or lock screen.

### Build on Linux

Install a C toolchain, Python 3 and Zig. Add Zig to your path, then run the following commands.

```sh
rustup target add armv7-unknown-linux-musleabihf
cargo install cargo-zigbuild --locked
cargo zigbuild --locked --release --target armv7-unknown-linux-musleabihf --features kindle
python3 kindle/package.py target/armv7-unknown-linux-musleabihf/release/folio "build/documents/Folio 2.sh"
```

### Install and check

**Upgrading from a launcher older than 0.12** — Do this once even if you have already updated the editor. Save a copy of the old `documents/Folio 2.sh` and back up `folio/` to a computer. The new launcher leaves your library, sync configuration, public key and legacy editor slots in place.

1. Close Folio and other readers. Wait for Kindle Home. Connect by USB and extract the installer on your computer. Replace **only** `documents/Folio 2.sh` on the Kindle with the extracted file. For a local build, use `build/documents/Folio 2.sh`. Keep the file intact.
2. Eject, disconnect and open **Folio 2** in Library. Choose **Sidebar → Settings → Sync & services → Software updates**. Check for **Kindle Scribe · Runtime updates**. If you see **Editor only**, the old script is still launching Folio. Test a line in a disposable notebook, close normally and reopen to verify the ink.
3. To import a PDF, close Folio, copy the file to `folio/import/` over USB and eject. Reopen Folio and choose **Sidebar → Settings → PDFs & imports**. Kindle imports are limited to 64 MiB.

Always close Folio and wait for the native screen before connecting USB.

### Future Kindle updates

In **Software updates**, choose **Check for updates → Download & install** with Wi-Fi and at least 30% charge. Tap **Close Folio** when the download is ready. Reopen from Library, try the new version and use **… → Close Folio** to confirm it. A PIN or sleep handoff alone cannot confirm a trial. If the first session ends that way, reopen the previous version and retry the update when convenient.

The signed runtime includes the editor, input and display driver, device checks, supervisor, UI management, sleep and wake, and Home handoff. The USB script, bundled recovery program and verification rules stay fixed. Changing these or an incompatible protocol requires another USB install. The new updater needs a published release with a signed Kindle runtime. See [how signing and recovery work](../updates-worker/README.md#kindle-launcher-updates).

### Automatic sync

With WebDAV enabled, Folio 0.12.2 queues one background sync after the first page appears on launch or return from sleep. On Kindle this requires Folio to reopen, automatically or by hand. A background system wake leaves sync idle. Folio respects paused sync and safe mode, and leaves Wi-Fi and airplane mode under your control.

If the connection fails, Folio retries after delays of 3, 10, 30 and 60 seconds. Login errors appear immediately. The five-minute schedule continues while Folio is open. To check wake sync, edit a synced Markdown file on another device while the Scribe sleeps, let that device sync, then wake the Scribe and check the file in **Settings → Obsidian vault**.

### Sleep and wake

On a first-generation Scribe running firmware 5.16–5.19 or exactly 5.20.2.0.1, Folio can show **Sleeping** over your notebook or annotated PDF. Toolbars disappear. Menus and text editors get a plain background. The sleep image stays in memory and never enters the vault.

**Anyone nearby can read the page while the Scribe sleeps.** The feature defaults to on. To use the Kindle wallpaper, switch off **Sidebar → Settings → Show page during sleep** or close Folio and create an empty file called `folio/sleep-card-off` over USB. Remove the file to turn it back on. Either choice leaves automatic return and wake sync unchanged.

Folio watches Kindle’s sleep events and the physical power button. The button stays available to Kindle. After saving ink and releasing input, Folio checks that the native power service reports screensaver mode, the standard screensaver is present and the device has no PIN. During a verified handoff the supervisor can keep the native renderers it paused under watchdog protection. Kindle still handles suspend, wake and unlocking.

Folio submits the sleep image early and checks the framebuffer again roughly 0.55 and 1.55 seconds after detecting sleep. Only a changed image triggers a repair. A later wallpaper refresh can still win. A PIN, an unknown screensaver, compatibility mode, a rapid wake, deep sleep before drawing or an uncertain power state leaves the display to Kindle. Home can appear briefly while Folio checks the wake event and restarts the editor.

**Testing 5.20.2.0.1** — In **Settings → Sync & services → Software updates**, select **Beta**, check for updates and install. Tap **Close Folio**, launch Folio again and use **… → Close Folio** once to confirm the new runtime. Reopen and test sleep on a disposable page. The current beta still saves the page and starts a fresh editor on wake.

To diagnose a wallpaper issue, save `folio/folio-v2.log` before reopening manually. Check the `folio-kindle-runtime/1` version. On firmware 5.20.2.0.1 the `Supervisor armed` line should include `scribe=true firmware=5.20.2.0.1 supported=true`. With no PIN and the default settings, look for `hybrid=true auto_return=true`. These indicate eligibility. Individual renderer and screen checks follow. `Sleep: card_enabled=true buffer_ready=true` means the editor can prepare an image. Look for `UI: guarded sleep display armed`, `Sleep: submitted Sleeping card`, `Sleep: repaired Sleeping card` or `Sleep: keeping native screen` and the surrounding `Power:` lines. These are reports from software. Check the actual screen after a few seconds.

On a recognized Scribe without a PIN, Folio requires a sleep event or a power transition confirmed by the sleeping state, followed by an explicit `outOfScreenSaver` event. It allows up to six seconds for the device to settle, checks for a stable active screen, verifies the hardware and takes a fresh screen backup. It never sends a synthetic power press or requests Home on this path. A timer, a kernel wake or an active state alone cannot trigger a return.

- **What returns** — Folio saves the current notebook and page. Zoom, pan and focus mode return once if the same page and revision are still available. The editor restarts, so undo history, selections, open menus and unfinished text box edits do not return. Finish typing before sleep.
- **When to reopen manually** — With a device PIN, compatibility mode, an unsupported firmware version or a missing power event, unlock normally and open Folio from Library. A wake event alone cannot establish that the PIN was accepted. Another sleep during wake or a lost event listener also requires a manual reopen.
- **Disable automatic return** — Close Folio and place an empty file named `wake-resume-off` in `folio/` over USB. Remove it to allow automatic return again. This setting leaves the normal drawing mode unchanged.
- **Device check** — Zoom in on page two, draw a line, put the Scribe to sleep and wake it. Check that native sleep and lock screens remain usable, then check the saved line and zoom. Try a quick wake, a longer sleep, and the cover if you use one. Close normally after testing.
- **If Home stays visible** — Save `folio/folio-v2.log` before manually opening Folio. If you already reopened, `folio/last-wake.log` keeps the latest result and its time in Unix milliseconds. “Manual return” explains the failed check. “Wake accepted” means Folio started relaunching. “Resumed editor reached its first frame” means the editor reported progress, which cannot confirm the physical screen updated. The bootstrap version at the top of the main log may remain 0.12.0 after an in-app update. Check the `folio-kindle-runtime/1` line for the running version.

### Recovery and removal

- **Start the USB recovery copy** — Close Folio or restart the Kindle. Create an empty file named `safe-mode` directly inside `folio/` over USB, with no extension. Eject and open Folio. This bypasses downloaded slots and pauses automatic sync, software updates, UI suspension, automatic wake return and hardware pen mode. Normal handwriting stays available. Remove the file while Folio is closed to resume normal launches. Safe mode leaves pending updates intact.
- **Undo a runtime update** — Under **Software updates**, tap **Restore previous runtime** and confirm, close and reopen. If Folio cannot open, remove `safe-mode` and create an empty `folio/force-rollback` file instead. The next normal launch cancels an unconfirmed update or switches to the previous version. To start over with the USB version, move only `folio/updates/runtime-v1/` to your computer while Folio is closed. Save `folio/folio-v2.log` and `folio/updates/runtime-v1/update.log` for troubleshooting.
- **Ghosting or clock overlay** — Use **… → Refresh**. If Home reacts to touches, stop using Folio. Save `folio/folio-v2.log` before relaunching.
- **Compatibility mode** — Create an empty file named `folio/ui-suspension-off` over USB to keep the native UI running. Framebuffer monitoring stays on. For pen issues, try `folio/pen-mode-off`. Remove either file to revert that setting.
- **Blank screen after closing** — Allow a few seconds for Home to repaint. If the Kindle is still blank, press Power briefly to sleep and again to wake. Save `folio/folio-v2.log` before reopening Folio. Look for `requested native Home redraw` or `Home redraw unavailable`. The first confirms the system accepted the request. Only a device check can confirm that Home became visible.
- **Frozen screen** — Wait about 45 seconds for recovery. If the Kindle remains unresponsive, hold Power for about 40 seconds, release it and let the Kindle restart. Recent changes may be lost.
- **Uninstall** — Close Folio, back up the library, then remove `documents/Folio 2.sh` and `folio/native-v2/`. To clear downloaded software, move `folio/updates/` aside and keep a copy of its public trust.json. Keep the rest of `folio/`. This leaves cloud data untouched.
- **Restore the old USB launcher** — Replace `documents/Folio 2.sh` with the copy you saved. Its legacy editor slots may still be present. Keep sync off until you verify library compatibility. Using an older client with a vault that has been reset can bring back deleted files.

## Mac

On Apple Silicon with macOS 13 or later and Xcode Command Line Tools installed, run the following commands.

```sh
rustup target add aarch64-apple-darwin
bash mac/build.sh
open build/Mac/Folio.app
```

The app is signed locally. Copy the whole bundle to Applications to keep it. Choose **File → Import PDF…** or press **⌘O** to open a PDF.

## Windows

Use Windows 11 or a current Windows 10 build on an Intel or AMD x64 PC. Save **Folio-Windows-x64.exe** in a permanent folder outside your vault, open it, and pin that file to Start if desired. The app has no installer. A Windows publisher certificate is separate from the Folio update key. SmartScreen may show an unknown publisher. Check the file against the release’s `SHA256.txt` with `Get-FileHash .\Folio-Windows-x64.exe` in PowerShell.

- **Write** with a Windows Ink pen or the left mouse button. The eraser end works on pens that report it. Drag with touch or the right button to navigate. Hold Ctrl while scrolling to zoom. Use Ctrl+0 to reset the view.
- **Create** with Ctrl+N, import a PDF with Ctrl+O, paste text with Ctrl+V, undo with Ctrl+Z and redo with Ctrl+Y.
- **Sync** with Ctrl+S after configuring your existing WebDAV vault in **Sync & services**. Open the `notes` subfolder of the Folio folder in Obsidian.
- **Update** from **File → Software updates**. Choose **Check for updates**, download, close Folio, then open the original EXE again. The new editor runs from a verified slot. A clean exit confirms it. Keep launching the original EXE. Use **Restore previous editor** for rollback. If startup fails, close Folio, place an empty file named `force-rollback` in `%LOCALAPPDATA%\Folio` and reopen.
- **Uninstall** by quitting Folio and deleting the downloaded EXE and any shortcuts. Back up your data folder before removing local data or downloaded editors. Removing the EXE leaves the local library and cloud vault intact.

### Build and test on Windows

Install Rust via rustup, Visual Studio 2022 C++ Build Tools with the Windows SDK and Node.js 24. Use PowerShell in the repository root. To enable signed updates in a source build, set `FOLIO_UPDATE_PUBLIC_KEY` to the publisher’s base64 Ed25519 public key before building or supply the public `updates/trust.json` in the data folder.

```powershell
rustup target add x86_64-pc-windows-msvc
./windows/build.ps1 -Test
```

The output is `build/Folio-Windows-x64.exe`. Tests use temporary libraries, a local release fixture and a test signing key.

## Data and backups

| Device | Data folder |
| --- | --- |
| Kindle | `folio/` at the root of USB storage |
| Windows | `%LOCALAPPDATA%\Folio\` via **File → Open Folio folder** |
| Mac | `~/Library/Application Support/Folio/` via **File → Show Folio Folder** |

Quit Folio and copy the entire folder, including hidden files, before upgrading or resetting. It contains editable notebooks, PDF originals, Trash and sync state. The `notes/` subfolder is the Obsidian vault. Store backups securely because `folio.json` can contain plain-text credentials.

## Local tests

Install Python 3 and Pillow. On Linux and macOS the host build runs the editor without a GUI. These checks use temporary libraries and a mock vision endpoint.

```sh
cargo build --locked --release
for suite in sidebar shapes layers lasso editor markdown international pdf_view eink trash vault open_sync
do
  python3 "tests/$suite.py" target/release/folio || exit 1
done
```

For local sync tests, install [Worker dependencies](../worker/README.md) and run `python3 tests/notebook_sync.py target/release/folio` and `python3 tests/pdf_sync.py target/release/folio`. Both use local R2 emulation.

To test the [MCP server](../mcp-worker/README.md) with the host editor, run these commands from the repository root using Node.js 24. The tests use temporary OAuth credentials and local storage.

```sh
export FOLIO_BIN="$PWD/target/release/folio"
(cd mcp-worker && npm ci && npm test)
```


On Linux, build the Kindle renderer for the host with `cargo build --locked --release --features kindle`. Use `python3 tests/pan_preview.py target/release/folio` to exercise zoomed notebook and PDF panning against an emulated panel.

Run `python3 tests/launcher.py "build/documents/Folio 2.sh"` and `python3 tests/runtime_update.py` with Cargo, a C compiler and Node.js 24. The tests run the real bootstrap, session manager and update code with mock hardware, locally generated signing keys and a loopback release server. Verify responsiveness, screen refresh, input release and PIN behavior separately on your Scribe.
