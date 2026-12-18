# Signed Folio updates

Folio 0.10.1 and newer check [GitHub Releases](https://github.com/javiersuweijie/kindle-folio/releases) directly. The old update Worker is only needed to reach devices still running 0.10.0. The sync and MCP Workers and your private vault bucket stay separate.

## Install or update

Open **Sidebar → Settings → Sync & services → Software updates**. After a verified download, tap **Close Folio**, open it again for a trial and close normally to confirm. Older versions have **… → Close Folio**. For a Kindle launcher older than 0.12, [replace the USB script once](../docs/INSTALL.md#install-and-check) to receive launcher updates.

- **New installation** — Follow the [Kindle, Mac or Windows installation guide](../docs/INSTALL.md). The GitHub installer includes the public verification key. A source build without an embedded key needs the publisher’s public `trust.json` in the data folder’s `updates/` directory.
- **Already on 0.10.0** — Leave `updates/trust.json` in place. Once the maintainer has mirrored the migration release, open **Sidebar → Sync & services → Software updates**. Use **Stable → Check for updates → Download & install**. Wait for **Ready to try**, close normally, reopen and close once more to confirm the trial. If the old Worker is gone, install the full package manually.
- **After migration** — Check the editor version and run **Service health**. The GitHub Releases row should say **Signature verified**. The old launcher can still verify installed slots and use the old Worker if you roll back. The new editor ignores the old Worker URL. An existing local key takes precedence over the embedded one. Keep `mcpOrigin` in that file if configured.

Stable reads `releases/latest/download/manifest.json` without the GitHub API. Beta checks the 30 most recent releases for the highest published `vX.Y.Z-beta.N` prerelease and fetches that tag’s manifest. If none is present, choose Stable or wait for a new beta. A manual check may hit GitHub’s public rate limit. Downloads use the exact signed version’s `folio-kindle`, `folio-macos` or `Folio-Windows-x64.exe` asset. Windows uses the `windows-x64` manifest target and the same EXE for installation and updates. The downloaded EXE remains the launcher. It verifies each staged editor before running it from a separate slot. No GitHub account or token is required on devices.

## Kindle launcher updates

Each release from 0.12 ships one `folio-kindle` binary. Its two Ed25519 signatures in `manifest.json` cover the same file size and SHA-256 digest with different roles.

| Signed target | Who can use it | What it starts |
| --- | --- | --- |
| `kindle`, minimum launcher 1 | Legacy installations | Editor only |
| `kindle-runtime`, minimum launcher 2, runtime protocol 1 | New USB launcher | Supervisor, device checks, editor, driver and power handling |

The launcher reads the same public key as before. It keeps runtime state and two slots under `updates/runtime-v1/`. It inherits the automatic-check preference and channel, leaving legacy slots alone. The release check needs the runtime signature. Until a supporting release is published, a newer USB build may report that the latest release has no signed Kindle runtime.

1. The editor verifies the selected target, downloads to the inactive slot, checks its signature, architecture, size and digest, then stages the verified file. The running session keeps its current executable through sleep and wake.
2. At launch the bundled bootstrap verifies the selected slot again and records a trial before starting it. A saved trial marker after an interruption causes a return to the prior version. Only a successful session with editor progress, confirmed panel handoff, released input and completed UI cleanup promotes the slot.
3. The USB bootstrap watches the runtime separately. It allows 12 seconds for its first heartbeat and 20 seconds between later heartbeats while awake. A pending power transition with unreleased input has a shorter 2-second grace period. The inner supervisor retains its own editor watchdog. On supervisor failure, the USB copy replays the native UI ledger and the outer shell can retry recovery. A failed supervisor can also trigger a fallback after confirmation.
4. Future runtimes must keep the recovery ledger, command arguments, release handshake and pen reset compatible with the USB copy. Changes to the bootstrap, public key format or recovery protocol require a full installation. Signed native code runs with Folio's device privileges. Protect the signing key and review runtime changes before publication.

## Publish a release

1. **Reuse the original Ed25519 key pair.** A different key cannot update existing devices over the air. If you have never published or distributed a trust file, generate one once with Node.js 24 from this directory and back it up securely.

   ```sh
   node scripts/release.mjs init https://github.com "$HOME/Folio-release-keys"
   ```

2. In GitHub **Settings → Secrets and variables → Actions → Variables**, set the **repository variable** `FOLIO_TRUST_JSON` to your existing public trust JSON. It can also be configured in the protected `folio-release` environment. The workflow checks the signing key against its `publicKey` field. Never put a private key or vault credentials in this variable.
3. In the protected **folio-release** environment, set the **secret** `FOLIO_SIGNING_KEY` to the complete multiline contents of the original `signing.pem`. Keep the key private. Restrict release tags and require review for this environment. The publish job uses GitHub’s built-in token with `contents: write`. No Cloudflare credentials are used.
4. Check that the version exceeds the installed and previously published versions on that channel. Update `Cargo.toml`, `Cargo.lock`, Mac Info.plist and release labels together. Describe each change in [the changelog](../CHANGELOG.md). Write up to five short lines in `updates-worker/changes.txt`. These appear on the device and as bullets on the GitHub release page. Run **Release Folio** manually to build and test without publishing. Manual tests in the official repository can use the public verification key shipped with 0.10.4 when the repository variable is absent. Only the protected release jobs use the private signing key.
5. Push the matching tag on the reviewed commit, for example `v0.12.0`. The [workflow](../.github/workflows/release.yml) signs all three editors and the Kindle runtime, verifies the public key, checks for earlier releases and publishes the installers, engines, `manifest.json` and `SHA256.txt`. Stable is marked Latest. Tags like `v0.10.2-beta.1` create prereleases. Keep the Latest designation for complete stable app releases. Use a higher version for changed bytes.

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
- For the 0.12 Kindle launcher, follow [safe mode and runtime rollback](../docs/INSTALL.md#recovery-and-removal). On desktop or older Kindle launchers, tap **Restore previous editor** twice and reopen Folio. If Folio will not start, close or restart the device, then place an empty `force-rollback` file directly in `folio/` on Kindle or the Folio data folder on Mac or Windows. Reopen Folio. This cancels a pending trial or restores the last working copy. For a forced return to the bundled editor, move the entire `updates/` folder aside while Folio is closed. Inspect `updates/update.log` and `folio-v2.log` before the next launch.
- On a frozen Scribe, give the supervisor about 45 seconds. If needed, hold Power for about 40 seconds and release. Unsaved changes can be lost. Back up before trying new builds. Changes to the fixed USB recovery layer, desktop hosts or notebook schema require a new full package. Incompatible formats are blocked. A software rollback does not revert notebook edits or restore deleted files.

## Local verification

From this directory run `npm ci && npm test` with Node.js 24, zip and unzip. On Linux set `FOLIO_BIN` to the absolute path of the unpinned host build to test signed downloads, redirects, trial failures and rollback. Also set `FOLIO_LEGACY_BIN` to the original 0.10.0 Linux build to test a Worker-to-GitHub migration with local endpoints. Use `npm run check` for a dry run of the legacy Worker. These checks do not publish releases or touch a live bucket.
