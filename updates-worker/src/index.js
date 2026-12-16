// Public GETs over a dedicated release bucket. There is no vault binding or upload API.
const version = /^\d{1,3}\.\d{1,3}\.\d{1,3}(?:-beta\.[1-9]\d{0,2})?$/;
const target = /^(kindle|macos)$/;
function fail(status) {
  return new Response(null, { status, headers: { Allow: "GET, HEAD", "Cache-Control": "no-store" } });
}
export default {
  async fetch(req, env) {
    if (!["GET", "HEAD"].includes(req.method)) return fail(405);
    const u = new URL(req.url);
    const parts = u.pathname.split("/");
    const [_, api, action, arg, v] = parts;
    if (api !== "v1" || parts.length > 5) return fail(404);
    const head = req.method === "HEAD";
    const json = (body) =>
      new Response(head ? null : JSON.stringify(body), {
        headers: { "Content-Type": "application/json", "Cache-Control": "public, max-age=60" },
      });
    const bucket = env.RELEASES;
    try {
      if (action === "latest" && parts.length === 4 && target.test(arg)) {
        const channel = u.searchParams.get("channel") ?? "stable";
        if (!["stable", "beta"].includes(channel)) return fail(400);
        const release = await bucket.get("channels/" + channel + ".json");
        if (!release) return fail(404);
        const record = await release.json();
        return record.channel === channel && record.targets?.[arg]
          ? json(record.targets[arg])
          : fail(503);
      }
      if (action === "releases" && parts.length === 3) {
        const page = await bucket.list({
          prefix: "catalog/",
          limit: 100,
          cursor: u.searchParams.get("cursor") || undefined,
        });
        return json({
          versions: page.objects.map((o) => o.key.slice(8, -5)).filter((x) => version.test(x)),
          next: page.truncated ? page.cursor : null,
        });
      }
      if (action === "releases" && parts.length === 4 && version.test(arg)) {
        const record = await bucket.get("catalog/" + arg + ".json");
        return record ? json(await record.json()) : fail(404);
      }
      if (action === "download" && parts.length === 5 && target.test(arg) && version.test(v)) {
        const key = "engines/" + arg + "/" + v;
        const file = head ? await bucket.head(key) : await bucket.get(key);
        if (!file) return fail(404);
        return new Response(head ? null : file.body, {
          headers: {
            "Content-Type": "application/octet-stream",
            "Content-Length": String(file.size),
            "Content-Disposition": 'attachment; filename="folio-' + arg + "-" + v + '"',
            "X-Content-Type-Options": "nosniff",
            ETag: file.httpEtag,
            "Cache-Control": "public, max-age=31536000, immutable",
          },
        });
      }
      return fail(404);
    } catch {
      return fail(503);
    }
  },
};
