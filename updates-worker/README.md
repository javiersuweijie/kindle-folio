# Signed Folio updates

The dedicated `folio-updates` Worker serves the Mac and first-generation Scribe editors from **folio-releases**, a private R2 bucket. Release downloads and notes are public. Keep notebooks, credentials and private release notes out of this bucket. The Worker has no sync or MCP bindings, upload route or scheduled jobs.

## One-time setup on your Mac

Use Node.js 24 LTS. In Terminal, change into the folder containing this file and the **folio-updates** `wrangler.toml`. Check that the Worker and bucket names are unused. Change them in the configuration and commands if needed.

```sh
npm ci
npm test
npm run check
npx wrangler login
npx wrangler whoami
npx wrangler r2 bucket create folio-releases
npm run deploy
```

Verify the account before creating resources. Cloudflare charges may apply. Leave R2 public access disabled. Use the HTTPS origin printed by Wrangler below, without a trailing slash.

```sh
node scripts/release.mjs init https://folio-updates.YOUR-SUBDOMAIN.workers.dev "$HOME/Folio-release-keys"
```

This generates a new Ed25519 publisher identity. Run it **once** and back up the key directory securely. Keep `signing.pem` private and outside your vault. Anyone with this key and publication access can distribute executable software. The Worker and devices only need the signed files or public configuration.

### Install the app and public key

1. Close Folio and back up the complete data folder. The original portrait Scribe must already support Library scriptlets. Copy the new **documents/Folio 2.sh** from the Kindle ZIP over USB, replacing only the old launcher. On Apple Silicon, replace the entire Folio.app bundle. The Mac build is ad hoc signed and requires macOS 13 or later.
2. Copy **only** `trust.json` into the data folder's `updates/` directory. Create it if needed. On Kindle use `folio/updates/trust.json`. On Mac use `~/Library/Application Support/Folio/updates/trust.json`. Keep it outside `notes/`. This file pins the URL and public key. Protect it and the launcher from unauthorized local changes.
3. Eject and unplug the Scribe before opening Folio. The app works offline without setup. With an empty release bucket the first check reports that no release has been published.
4. After publishing, open **Sidebar → Sync & services → Software updates**. Check the installed version and tap **Check for updates** or the last-check row. **Service health** can probe WebDAV capabilities, update signatures and optional MCP discovery. To check MCP, add `"mcpOrigin": "https://your-mcp-host"` to the public configuration. Discovery checks availability only. No MCP tokens are needed.

### Publish the initial release from the kit

The standalone kit includes `engines/kindle` and `engines/macos`. In a source checkout, use the built ARM executable and the signed `Folio.app/Contents/MacOS/folio-engine` instead. Use these commands for a local release or use the tag workflow below. Publish each version once.

```sh
export FOLIO_KEY_FILE="$HOME/Folio-release-keys/signing.pem"
node scripts/release.mjs pack 0.10.0 engines/kindle engines/macos changes.txt release-out
```

Create S3 credentials restricted to **Object Read & Write** for the release bucket alone. Set `R2_ACCOUNT_ID`, `R2_ACCESS_KEY_ID` and `R2_SECRET_ACCESS_KEY` in your shell from a password manager. Set `R2_RELEASE_BUCKET` if you changed the bucket name. Keep these values out of the Worker configuration and devices.

```sh
node scripts/publish.mjs release-out "$HOME/Folio-release-keys/trust.json"
```

The publisher checks both signatures and hashes, uploads immutable engine files and metadata, then advances one channel with a conditional write. Retry an interrupted publish with the same output directory. Use a higher version for changed bytes. Clients already on 0.10.0 should show **Up to date**. Metadata may be cached for a minute.

### Publish future builds from GitHub Actions

The source includes two workflows. Run **Release Folio** manually from a branch to test and build without publishing. For automatic releases, install the workflow files in your GitHub repository, protect release tags and create a **folio-release** environment with required reviewers. Scope credentials to this environment.

| GitHub environment setting | Value |
| --- | --- |
| Secret `FOLIO_SIGNING_KEY` | Complete multiline contents of signing.pem |
| Secrets `R2_ACCESS_KEY_ID`, `R2_SECRET_ACCESS_KEY` | Release-only R2 credentials |
| Variables `R2_ACCOUNT_ID`, `R2_RELEASE_BUCKET` | Account ID and release bucket |
| Variable `FOLIO_TRUST_JSON` | Complete public trust.json |

Update the version in Cargo.toml, Cargo.lock, Mac Info.plist and release labels. Add up to five short lines to `updates-worker/changes.txt`. Tag the reviewed commit with the same version prefixed with `v`, such as `v0.10.1-beta.1` or `v0.10.1`. The publisher verifies the compiled version marker. Stable and beta have independent channels. New app tags never deploy Workers.

**Deploy one Folio Worker** is a separate manual workflow. Only use it after checking that the chosen service's committed Wrangler configuration matches your existing deployment. Its environment matches the directory name and needs a `CLOUDFLARE_ACCOUNT_ID` variable and a scoped `CLOUDFLARE_API_TOKEN` secret.

## Installation and recovery

- Checks run at most daily while idle and connected. Manual checks are always available after setup. No automatic downloads. Choose **Download & install**, wait for **Ready to try**, close Folio normally, then reopen it. Keep Wi-Fi available while downloading. The Scribe needs at least 30% charge and the file size plus 64 MiB free.
- The launcher verifies the editor again before starting it. A first session must render and close cleanly. A failed or interrupted trial returns to the previous editor on the next launch. A failed download never replaces the running editor. Retry it from the beginning.
- To undo an installation, tap **Restore previous editor** twice and reopen Folio. If Folio will not start, close or restart the device, then place an empty `force-rollback` file directly in `folio/` on Kindle or the Folio data folder on Mac. Reopen Folio. This cancels a pending trial or restores the last working copy. For a forced return to the bundled editor, move the entire `updates/` folder aside while Folio is closed. Inspect `updates/update.log` and `folio-v2.log` before the next launch.
- On a frozen Scribe, give the supervisor about 45 seconds. If needed, hold Power for about 40 seconds and release. Unsaved changes can be lost. Back up before trying new builds. Changes to the supervisor, AppKit host, launcher or notebook schema require a new full package. Incompatible formats are blocked. A software rollback does not revert notebook edits or restore deleted files.

## Local verification

Run `npm test` for local R2 and publisher tests. Run `FOLIO_BIN=/absolute/path/to/linux/folio npm test` on Linux to also exercise the editor, signature checks, simulated failures and recovery. Use `npm run check` for a dry run. No tests write to a live bucket.
