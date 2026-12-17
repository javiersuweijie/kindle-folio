# Signed Folio updates

Folio 0.10.1 and newer check [GitHub Releases](https://github.com/javiersuweijie/kindle-folio/releases) directly. The old update Worker is only needed to reach devices still running 0.10.0. The sync and MCP Workers and your private vault bucket stay separate.

## Install or update

From 0.11.1, **Software updates → Close Folio** appears after a verified download and during the trial. Open Folio again to start the trial, then close normally to confirm it. If you are updating from an older editor, use **… → Close Folio** for the first exit. Kindle owners need the [0.11.1 USB launcher](../docs/INSTALL.md#install-and-check) for the Home redraw fix.

- **New installation** — Follow the [Kindle, Mac or Windows installation guide](../docs/INSTALL.md). The GitHub installer includes the public verification key. A source build without an embedded key needs the publisher’s public `trust.json` in the data folder’s `updates/` directory.
- **Already on 0.10.0** — Leave `updates/trust.json` in place. Once the maintainer has mirrored the migration release, open **Sidebar → Sync & services → Software updates**. Use **Stable → Check for updates → Download & install**. Wait for **Ready to try**, close normally, reopen and close once more to confirm the trial. If the old Worker is gone, install the full package manually.
- **After migration** — Check the editor version and run **Service health**. The GitHub Releases row should say **Signature verified**. The old launcher can still verify installed slots and use the old Worker if you roll back. The new editor ignores the old Worker URL. An existing local key takes precedence over the embedded one. Keep `mcpOrigin` in that file if configured.

Stable reads `releases/latest/download/manifest.json` without the GitHub API. Beta checks the 30 most recent releases for the highest published `vX.Y.Z-beta.N` prerelease and fetches that tag’s manifest. If none is present, choose Stable or wait for a new beta. A manual check may hit GitHub’s public rate limit. Downloads use the exact signed version’s `folio-kindle`, `folio-macos` or `Folio-Windows-x64.exe` asset. Windows uses the `windows-x64` manifest target and the same EXE for installation and updates. The downloaded EXE remains the launcher. It verifies each staged editor before running it from a separate slot. No GitHub account or token is required on devices.

## Publish a release

1. **Reuse the original Ed25519 key pair.** A different key cannot update existing devices over the air. If you have never published or distributed a trust file, generate one once with Node.js 24 from this directory and back it up securely.

   ```sh
   node scripts/release.mjs init https://github.com "$HOME/Folio-release-keys"
   ```

2. In GitHub **Settings → Secrets and variables → Actions → Variables**, set the **repository variable** `FOLIO_TRUST_JSON` to your existing public trust JSON. It can also be configured in the protected `folio-release` environment. The workflow checks the signing key against its `publicKey` field. Never put a private key or vault credentials in this variable.
3. In the protected **folio-release** environment, set the **secret** `FOLIO_SIGNING_KEY` to the complete multiline contents of the original `signing.pem`. Keep the key private. Restrict release tags and require review for this environment. The publish job uses GitHub’s built-in token with `contents: write`. No Cloudflare credentials are used.
4. Check that the version exceeds the installed and previously published versions on that channel. Update `Cargo.toml`, `Cargo.lock`, Mac Info.plist and release labels together. Describe each change in [the changelog](../CHANGELOG.md). Write up to five short lines in `updates-worker/changes.txt`. These appear on the device and as bullets on the GitHub release page. Run **Release Folio** manually to build and test without publishing. Manual tests in the official repository can use the public verification key shipped with 0.10.4 when the repository variable is absent. Only the protected release jobs use the private signing key.
5. Push the matching tag on the reviewed commit, for example `v0.10.1`. The [workflow](../.github/workflows/release.yml) signs all three editors, verifies the public key, checks for earlier releases and publishes the installers, engines, `manifest.json` and `SHA256.txt`. Stable is marked Latest. Tags like `v0.10.2-beta.1` create prereleases. Keep the Latest designation for complete stable app releases. Use a higher version for changed bytes.

## Migrate existing Worker users

Keep the original update Worker and its URL online. **Use the dedicated release bucket** (usually `folio-releases`). Do not upload anything to the notebook bucket. No Worker redeploy or device reconfiguration is required.

1. From `updates-worker/`, download the published engines and signed manifest into a new directory. With Node.js 24, verify both editors against the original public key. These commands prepare the four objects locally. GitHub releases no longer include a migration archive.

   ```sh
   bridge=$(mktemp -d)
   gh release download v0.10.1 --dir "$bridge" -p folio-kindle -p folio-macos -p manifest.json
   mkdir -p "$bridge"/engines/{kindle,macos} "$bridge"/{catalog,channels}
   mv "$bridge/folio-kindle" "$bridge/engines/kindle/0.10.1"
   mv "$bridge/folio-macos" "$bridge/engines/macos/0.10.1"
   mv "$bridge/manifest.json" "$bridge/catalog/0.10.1.json"
   cp "$bridge/catalog/0.10.1.json" "$bridge/channels/stable.json"
   node scripts/publish.mjs --verify "$bridge" "$HOME/Folio-release-keys/trust.json"
   ```

2. Choose one upload method.

   **Recommended script** — Use your existing release-only R2 Object Read & Write credentials in `R2_ACCOUNT_ID`, `R2_ACCESS_KEY_ID` and `R2_SECRET_ACCESS_KEY`. Set `R2_RELEASE_BUCKET` if renamed. The script verifies both files, refuses downgrades, resumes identical uploads and updates the channel last with a conditional write.

   ```sh
   npm ci --ignore-scripts
   node scripts/publish.mjs "$bridge" "$HOME/Folio-release-keys/trust.json"
   ```

   **Cloudflare dashboard** — The dashboard cannot enforce the script’s version or concurrency checks. Check the existing channel first. Upload the four prepared files to the exact keys below, without a ZIP or parent folder. Never overwrite a version with different bytes. Upload the channel **last**, once both engines and the catalog are in place.

   | Order | Object key for 0.10.1 stable |
   | --- | --- |
   | 1 | `engines/kindle/0.10.1` |
   | 2 | `engines/macos/0.10.1` |
   | 3 | `catalog/0.10.1.json` |
   | 4 | `channels/stable.json` |

3. Allow a minute for caching. Check `/v1/latest/kindle?channel=stable` and `/v1/latest/macos?channel=stable` on the old Worker, then try one older device. Older clients reject redirects. Stable and beta signatures are distinct. Beta users can select Stable if the stable build is newer, or you can mirror a newer signed beta bridge separately.
4. Leave this one release available for late devices. Subsequent updates go directly to GitHub. After retiring the Worker, devices that missed the migration need a full installation. If the original signing key was lost, back up and install a trusted full package manually, moving the old `updates/` directory aside while Folio is closed. Do not replace a device’s public key based on an unverified download.

### Offline option with the migration kit

If you have the separate 0.10.1 migration kit with `engines/kindle` and `engines/macos`, you can sign a bridge on your own Mac. Use the same original key pair that signs future GitHub releases. Run the following from the extracted kit with Node.js 24.

```sh
node scripts/release.mjs bridge 0.10.1 "$HOME/Folio-release-keys"
node scripts/publish.mjs --verify r2-upload "$HOME/Folio-release-keys/trust.json"
```

This generates the four files in `r2-upload/` without sending anything. Use that folder for either upload method above. These locally built editors rely on the installed trust file. Pick one bridge per version. The GitHub build embeds the public key, so its bytes can differ. Leave an existing R2 version untouched and publish a higher version for replacements. Until the first GitHub release is live, migrated editors cannot check for a newer version.

## Recovery

- Checks run at most daily while idle and connected. Manual checks are always available after setup. No automatic downloads. Choose **Download & install**, wait for **Ready to try**, close Folio normally, then reopen it. Keep Wi-Fi available while downloading. The Scribe needs at least 30% charge and the file size plus 64 MiB free.
- The launcher verifies the editor again before starting it. A first session must render and close cleanly. A failed or interrupted trial returns to the previous editor on the next launch. A failed download never replaces the running editor. Retry it from the beginning.
- To undo an installation, tap **Restore previous editor** twice and reopen Folio. If Folio will not start, close or restart the device, then place an empty `force-rollback` file directly in `folio/` on Kindle or the Folio data folder on Mac or Windows. Reopen Folio. This cancels a pending trial or restores the last working copy. For a forced return to the bundled editor, move the entire `updates/` folder aside while Folio is closed. Inspect `updates/update.log` and `folio-v2.log` before the next launch.
- On a frozen Scribe, give the supervisor about 45 seconds. If needed, hold Power for about 40 seconds and release. Unsaved changes can be lost. Back up before trying new builds. Changes to the supervisor, AppKit host, launcher or notebook schema require a new full package. Incompatible formats are blocked. A software rollback does not revert notebook edits or restore deleted files.

## Local verification

From this directory run `npm ci && npm test` with Node.js 24, zip and unzip. On Linux set `FOLIO_BIN` to the absolute path of the unpinned host build to test signed downloads, redirects, trial failures and rollback. Also set `FOLIO_LEGACY_BIN` to the original 0.10.0 Linux build to test a Worker-to-GitHub migration with local endpoints. Use `npm run check` for a dry run of the legacy Worker. These checks do not publish releases or touch a live bucket.
