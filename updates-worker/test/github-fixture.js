import { createServer } from "node:http";
import { once } from "node:events";

// The old and new editor see the same untouched test trust.json. Serve both
// protocols on loopback so the test can shut off Worker routes after migration.
export async function githubFixture(bucket, worker) {
  const repo = "javiersuweijie/kindle-folio";
  const prefix = "/" + repo + "/releases/";
  const fixture = { requests: [], legacy: true, redirect: "", beta: [], prefix };
  const server = createServer(async (req, res) => {
    const path = req.url;
    fixture.requests.push(path);
    const redirect = (Location) => res.writeHead(302, { Location }).end();
    const missing = () => res.writeHead(404).end();
    if (path.startsWith("/v1/") && fixture.legacy) {
      const old = await fetch(worker + path);
      return res.writeHead(old.status).end(Buffer.from(await old.arrayBuffer()));
    }
    if (path === "/repos/" + repo + "/releases?per_page=30") {
      return res.end(JSON.stringify(fixture.beta));
    }
    if (path === prefix + "latest/download/manifest.json") {
      if (fixture.redirect) return redirect(fixture.redirect);
      const item = await bucket.get("channels/stable.json");
      if (!item) return missing();
      const { version } = await item.json();
      return redirect(prefix + "download/v" + version + "/manifest.json");
    }
    if (path.startsWith(prefix + "download/v")) {
      const [version, asset] = path.slice((prefix + "download/v").length).split("/");
      if (asset === "manifest.json") {
        const item = await bucket.get(
          "channels/" + (version.includes("-") ? "beta" : "stable") + ".json",
        );
        return item ? res.end(await item.text()) : missing();
      }
      if (asset === "folio-macos") return redirect("/assets/" + version);
    }
    if (path.startsWith("/assets/")) {
      const item = await bucket.get("engines/macos/" + path.split("/").pop());
      if (item)
        return res
          .writeHead(200, { "Content-Length": item.size })
          .end(Buffer.from(await item.arrayBuffer()));
    }
    return missing();
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  fixture.origin = "http://127.0.0.1:" + server.address().port;
  fixture.close = () => server.close();
  return fixture;
}
