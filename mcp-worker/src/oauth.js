import { OAuthProvider, AuthorizationError } from "@cloudflare/workers-oauth-provider";
import { bytes } from "./vault.js";

const escape = (text) => String(text).replace(/[&<>"']/g, (c) => "&#" + c.charCodeAt(0) + ";");
const hash = (value) => crypto.subtle.digest("SHA-256", bytes(value));
export const ownerVersion = async (env) =>
  Array.from(new Uint8Array(await hash(env.MCP_OWNER_KEY))).join(".");

function consent(details, handle, writes) {
  return `<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Connect to Folio</title>
<style>
body{font:17px/1.5 system-ui;color:#191919;max-width:30rem;margin:8vh auto;padding:0 1.4rem;overflow-wrap:anywhere}
h1{font-size:1.6rem} label{display:block;margin:1rem 0} button,input{font:inherit}
input[type=password]{display:block;width:100%;box-sizing:border-box;padding:.6rem;border:1px solid;border-radius:.5rem}
button{cursor:pointer;padding:.55rem 1rem;margin:.35rem .4rem 0 0;border:1px solid #191919;background:white;border-radius:.6rem}
button[value=approve]{background:#191919;color:white}small{display:block}
</style>
<h1>Connect to Folio</h1>
<p><b>${escape(details.clientName)}</b> wants to read your synced notes, tasks and page images.</p>
<p>Access goes to <strong>${escape(details.redirectHost)}</strong>. ${details.clientDomain ? "Client domain " + escape(details.clientDomain) + "." : "This app supplied its own name."}
${details.redirectIsLoopback ? "This is an app on your computer." : ""} Continue only if you started this connection and recognize the destination.</p>
<form method="post" action="/authorize">
<input type="hidden" name="handle" value="${escape(handle)}">
${writes ? '<label><input name="write" type="checkbox" value="yes"> Also allow creating and editing Markdown notes and uploading PDFs</label>' : ""}
<label>Folio MCP owner key<input type="password" autocomplete="current-password" name="key" required></label>
<small>Use the separate owner key for this server. Keep your WebDAV password private.</small>
<button name="decision" value="approve">Connect</button>
<button name="decision" value="deny" formnovalidate>Cancel</button></form></html>`;
}

const authorization = {
  async fetch(req, env) {
    const url = new URL(req.url);
    if (url.pathname !== "/authorize") return new Response("Use /mcp", { status: 404 });
    const api = env.OAUTH_PROVIDER;
    try {
      if (req.method === "GET") {
        const request = await api.parseAuthRequest(req);
        const details = await api.describeConsent(request);
        const prompt = await api.beginConsent(request);
        prompt.headers.set("Content-Type", "text/html; charset=utf-8");
        prompt.headers.set("Cache-Control", "no-store");
        // no-referrer turns the browser's form POST Origin into "null".
        // Keep the origin check below without forwarding the OAuth query string.
        prompt.headers.set("Referrer-Policy", "strict-origin");
        return new Response(consent(details, prompt.handle, env.ALLOW_WRITES === "true"), {
          headers: prompt.headers,
        });
      }
      if (
        req.method !== "POST" ||
        req.headers.get("Origin") !== url.origin ||
        !req.headers.get("Content-Type")?.startsWith("application/x-www-form-urlencoded")
      ) {
        return new Response(
          "Folio could not verify this form submission. Restart the connection from your MCP client in a new browser tab.",
          { status: 403, headers: { "Cache-Control": "no-store" } },
        );
      }
      const form = await req.formData();
      const handle = String(form.get("handle"));
      if (form.get("decision") !== "approve") {
        const denied = await api.denyConsent(req, handle);
        denied.headers.set("Referrer-Policy", "no-referrer");
        return new Response(null, { status: 302, headers: denied.headers });
      }
      const expected = await hash(env.MCP_OWNER_KEY);
      if (!crypto.subtle.timingSafeEqual(expected, await hash(form.get("key") || ""))) {
        return new Response("Incorrect owner key. Go back to try again.", { status: 403 });
      }
      const write = env.ALLOW_WRITES === "true" && form.get("write") === "yes";
      const scope = write ? ["folio:read", "folio:write"] : ["folio:read"];
      const approved = await api.approveConsent(req, handle, { scope });
      const { redirectTo } = await api.completeAuthorization({
        request: approved.request,
        userId: "owner",
        metadata: {},
        scope,
        props: { owner: await ownerVersion(env), write },
      });
      approved.headers.set("Location", redirectTo);
      approved.headers.set("Referrer-Policy", "no-referrer");
      return new Response(null, { status: 302, headers: approved.headers });
    } catch (err) {
      if (!(err instanceof AuthorizationError)) throw err;
      return new Response("Invalid or expired request. Reconnect from your MCP client.", {
        status: 400,
      });
    }
  },
};

// A missing binding used to make every discovery request fail with the same
// generic 503. Report only static setup instructions, never a binding value.
function configurationError(env) {
  const problems = [];
  if (typeof env.NOTES?.head !== "function")
    problems.push("Bind NOTES to your existing Folio R2 bucket.");
  if (typeof env.OAUTH_KV?.getWithMetadata !== "function")
    problems.push("Bind OAUTH_KV to a dedicated KV namespace.");
  if (typeof env.MCP_OWNER_KEY !== "string" || env.MCP_OWNER_KEY.trim().length < 32)
    problems.push("Set MCP_OWNER_KEY as a Worker secret with at least 32 characters.");
  return problems.join(" ");
}

const resourceMetadataPath = "/.well-known/oauth-protected-resource";

export function authenticated(handler) {
  return {
    async fetch(req, env, ctx) {
      const url = new URL(req.url);
      if (url.protocol !== "https:" && !["127.0.0.1", "localhost", "[::1]"].includes(url.hostname))
        return new Response("Use HTTPS.", { status: 403 });
      const problem = configurationError(env);
      if (problem)
        return new Response(req.method === "HEAD" ? null : "Folio MCP setup required. " + problem, {
          status: 503,
          headers: { "Cache-Control": "no-store" },
        });
      const provider = new OAuthProvider({
        apiRoute: "/mcp",
        apiHandler: handler,
        defaultHandler: authorization,
        clientIdMetadataDocumentEnabled: true,
        authorizeEndpoint: "/authorize",
        tokenEndpoint: "/token",
        clientRegistrationEndpoint: "/register",
        resourceMetadata: {
          resource: url.origin + "/mcp",
          authorization_servers: [url.origin],
          resource_name: "Folio",
        },
        requiredScopes: ["folio:read"],
        scopesSupported: ["folio:read", "folio:write"],
        accessTokenTTL: 3600,
        refreshTokenTTL: 30 * 86400,
      });
      // Some clients try the origin-level MCP discovery fallback first.
      // Serve the same document without a redirect or a second token audience.
      if (
        url.pathname === resourceMetadataPath &&
        ["GET", "HEAD", "OPTIONS"].includes(req.method)
      ) {
        url.pathname += "/mcp";
        return provider.fetch(new Request(url, req), env, ctx);
      }
      return provider.fetch(req, env, ctx);
    },
  };
}
