# Sync Folio through Cloudflare R2

The optional Worker exposes a WebDAV collection at `/dav/`. One private R2 bucket and one shared login serve your devices. Use a dedicated bucket with public access and `r2.dev` disabled. Cloudflare usage charges can apply. Data travels over HTTPS without end-to-end encryption.

> [!CAUTION]
> Anyone with the WebDAV login can erase the shared library. **Erase everywhere** clears the remote vault and wipes each linked Folio library on its next successful sync, including private notebooks and unsynced edits. **Clear this device** wipes the local library and pauses sync. Neither reset has Trash recovery. Keep independent backups.

## Deploy

Use Node.js 24 LTS and a Cloudflare account with Workers and R2 enabled. Check the Worker name, bucket name and username in [wrangler.toml](wrangler.toml). Keep the `NOTES` binding and daily Trash cleanup trigger.

From the repository root, install dependencies and run the local checks.

```sh
cd worker
npm ci
npm test
npm run check
```

For a new deployment, sign in, verify your account and create the bucket. Match the name in `wrangler.toml`.

```sh
npx wrangler login
npx wrangler whoami
npx wrangler r2 bucket create folio-notes
npm run deploy
npx wrangler secret put DAV_PASSWORD
```

Save the hostname printed by Wrangler. At the secret prompt, enter a unique random password of at least 16 characters. Keep Cloudflare API tokens and R2 keys off the devices.

**Updating an existing Worker?** Back up the bucket and both device libraries. Preserve the Worker name, bucket, domain and login. Run the local checks, verify your Cloudflare account and run only `npm run deploy` for the update. Wrangler keeps the existing secret. Avoid automatic expiry rules on the bucket.

## Connect each device

1. Start with the device that has the original notebooks. Enable Wi-Fi and open **Sidebar → Settings → Sync & services → WebDAV & Cloudflare R2**.
2. Enter the Worker hostname or the full `https://your-host/dav/` URL, the username (default `folio`) and the password. **Test connection** checks access without uploading.
3. Choose **Save & sync** to exchange supported files. Wait for completion before connecting the next device. Enable **Sync imported PDFs** on both devices to share PDF originals and editable annotations.
4. Tap the sync icon beside **…** to sync immediately. With sync enabled, Folio 0.12.2 also syncs on launch, on return from sleep and about every five minutes while open. Avoid running another sync service on the same vault.

Use **Sync & services → Review conflicts → Keep both** for simultaneous edits. Delete and restore notebooks through Folio. Deleted pages move to `notes/Archive/Folio/` for up to 30 days. The daily cleanup can permanently remove expired items.
