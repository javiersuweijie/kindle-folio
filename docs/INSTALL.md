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

**Upgrading to 0.11.1** — The Home redraw fix runs in the Kindle supervisor, which comes with the USB launcher. Back up the old `Folio 2.sh` and replace it once, even if you already installed the editor from Software updates. Keep the `folio/` folder and existing update key. The next launch installs the bundled editor and resets the previous editor selection. Future editor updates still work in the app.

1. Close Folio and other readers. Connect by USB and copy **only** `build/documents/Folio 2.sh` into the Kindle’s top-level `documents/` directory. Replace the previous launcher if present. Leave the embedded binary intact.
2. Eject and disconnect. Open **Folio 2** in Library. Draw in a disposable notebook, choose **… → Close Folio** and reopen it to verify the strokes. Check sleep, unlock and return to Home before relying on the app. Reopen Folio after sleep.
3. To import a PDF, close Folio, copy the file to `folio/import/` over USB and eject. Reopen Folio and choose **Sidebar → PDFs & imports**. Kindle imports are limited to 64 MiB.

Always close Folio and wait for the native screen before connecting USB.

### Recovery and removal

- **Ghosting or clock overlay** — Use **… → Refresh**. If Home reacts to touches, stop using Folio. Save `folio/folio-v2.log` before relaunching.
- **Compatibility mode** — Create an empty file named `folio/ui-suspension-off` over USB to keep the native UI running. Framebuffer monitoring stays on. For pen issues, try `folio/pen-mode-off`. Remove either file to revert that setting.
- **Blank screen after closing** — Allow a few seconds for Home to repaint. If the Kindle is still blank, press Power briefly to sleep and again to wake. Save `folio/folio-v2.log` before reopening Folio. Look for `requested native Home redraw` or `Home redraw unavailable`. The first confirms the system accepted the request. Only a device check can confirm that Home became visible.
- **Frozen screen** — Wait about 45 seconds for recovery. If the Kindle remains unresponsive, hold Power for about 40 seconds, release it and let the Kindle restart. Recent changes may be lost.
- **Uninstall** — Close Folio, back up the library, then remove `documents/Folio 2.sh` and `folio/native-v2/`. To clear downloaded software, move `folio/updates/` aside and keep a copy of its public trust.json. Keep the rest of `folio/`. This leaves cloud data untouched.
- **Roll back** — Reinstall your saved launcher. Keep sync off until you verify library compatibility. Using an older client with a vault that has been reset can bring back deleted files.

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
for suite in shapes lasso editor markdown international pdf_view eink trash vault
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
