// Client helper only. A short-lived loopback callback receives the OAuth code.
// Neither the file nor the owner's key is passed through an assistant.
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { auth } from "@modelcontextprotocol/sdk/client/auth.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { createServer } from "node:http";
import { once } from "node:events";
import { randomBytes } from "node:crypto";
import { readFile, stat } from "node:fs/promises";
import { basename } from "node:path";

export async function upload(endpoint, file, fetchFn = fetch, show = console.log) {
  const serverUrl = new URL(endpoint);
  if (
    serverUrl.pathname !== "/mcp" ||
    serverUrl.search ||
    serverUrl.hash ||
    (serverUrl.protocol !== "https:" && serverUrl.hostname !== "127.0.0.1")
  )
    throw new Error("Use your HTTPS Worker URL ending in /mcp.");
  if (!/\.pdf$/i.test(file) || (await stat(file)).size > 8 * 1024 * 1024)
    throw new Error("Choose a PDF up to 8 MiB.");
  const state = randomBytes(24).toString("hex");
  const pending = Promise.withResolvers();
  const callback = createServer((req, res) => {
    const url = new URL(req.url, "http://127.0.0.1");
    if (url.pathname !== "/callback" || url.searchParams.get("state") !== state) {
      res.writeHead(400).end();
      return;
    }
    res
      .writeHead(200, { "Content-Type": "text/plain", "Cache-Control": "no-store" })
      .end("Return to your terminal to check the upload.");
    pending.resolve(url.searchParams.get("code"));
  });
  callback.listen(0, "127.0.0.1");
  await once(callback, "listening");
  const redirectUrl = "http://127.0.0.1:" + callback.address().port + "/callback";
  const client = new Client({ name: "folio-pdf-upload", version: "1.0.0" });
  const timeout = setTimeout(() => pending.resolve(null), 300000);
  try {
    let registration, tokens, verifier;
    const provider = {
      redirectUrl,
      state: () => state,
      clientMetadata: {
        client_name: "Folio PDF upload",
        redirect_uris: [redirectUrl],
        grant_types: ["authorization_code"],
        response_types: ["code"],
        token_endpoint_auth_method: "none",
      },
      clientInformation: () => registration,
      saveClientInformation: (v) => {
        registration = v;
      },
      tokens: () => tokens,
      saveTokens: (v) => {
        tokens = v;
      },
      codeVerifier: () => verifier,
      saveCodeVerifier: (v) => {
        verifier = v;
      },
      redirectToAuthorization: (url) =>
        show("Open this link and enable writing for this upload.\n" + url),
    };
    const opts = { serverUrl, fetchFn, scope: "folio:read folio:write" };
    await auth(provider, opts);
    const code = await pending.promise;
    if (!code) throw new Error("Authorization cancelled or timed out.");
    await auth(provider, { ...opts, authorizationCode: code });
    const transport = new StreamableHTTPClientTransport(serverUrl, {
      authProvider: provider,
      fetch: fetchFn,
    });
    await client.connect(transport);
    if (!(await client.listTools()).tools.some((t) => t.name === "upload_pdf"))
      throw new Error("Enable ALLOW_WRITES and grant write access on the consent page.");
    const result = await client.callTool({
      name: "upload_pdf",
      arguments: {
        filename: basename(file),
        base64: (await readFile(file)).toString("base64"),
      },
    });
    if (result.isError) throw new Error(result.content[0].text);
    return result.structuredContent;
  } finally {
    clearTimeout(timeout);
    callback.close();
    await client.close();
  }
}

if (import.meta.main) {
  const [, , url, file] = process.argv;
  try {
    if (!url || !file) throw new Error('Usage: npm run upload -- https://your-host/mcp "Planner.pdf"');
    const result = await upload(url, file);
    console.log("Uploaded %s (%d pages). Use Sync now in Folio.", result.title, result.pages);
  } catch (err) {
    console.error(err.message);
    process.exitCode = 1;
  }
}
