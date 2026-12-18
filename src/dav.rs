//! Conservative two-way WebDAV. Never issue DELETE, never PUT over an unverified revision.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
// A DOS device name stays reserved even with an extension, e.g. NUL.md.
#[cfg(windows)]
pub(super) fn reserved(s: &str) -> bool {
    let base = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
        .is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}
pub(super) fn safe(s: &str) -> bool {
    #[cfg(windows)]
    if reserved(s) {
        return false;
    }
    !s.is_empty()
        && !s.starts_with('.')
        && !s.ends_with([' ', '.'])
        && s.len() <= 220
        && !s
            .chars()
            .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
}
pub(super) fn allowed(p: &Path) -> bool {
    matches!(
        p.extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "md" | "svg" | "pdf" | "folio" | "png" | "jpg" | "jpeg"
    )
}
struct Dav {
    agent: ureq::Agent,
    base: url::Url,
    auth: String,
    dirs: BTreeSet<String>,
    files: BTreeMap<String, String>,
    generation: Option<String>,
    trash_v1: bool,
    pdf_v1: bool,
}
impl Dav {
    fn url(&self, path: &str) -> url::Url {
        let mut u = self.base.clone();
        if !path.is_empty() {
            u.path_segments_mut()
                .unwrap()
                .pop_if_empty()
                .extend(path.split('/'));
        }
        u
    }
    fn req(&self, verb: &str, p: &str) -> ureq::Request {
        let request = self
            .agent
            .request(verb, self.url(p).as_str())
            .set("Authorization", &self.auth)
            .set("X-Folio-Reset", "1");
        if let Some(id) = &self.generation {
            request.set("X-Folio-Generation", id)
        } else {
            request
        }
    }
    fn index(&mut self, dir: &str, depth: usize) -> R<()> {
        if depth > 16 || self.dirs.len() > 512 {
            return Err("Use a smaller vault folder".into());
        }
        let path = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        let res = self
            .req("PROPFIND", &path)
            .set("Depth", "1")
            .set("Content-Type", "application/xml")
            .send_string(
                r#"<propfind xmlns="DAV:"><prop><resourcetype/><getetag/></prop></propfind>"#,
            )
            .map_err(network)?;
        if res.status() != 207 {
            return Err("Expected WebDAV multistatus".into());
        }
        if depth == 0 {
            let generation = if res.header("X-Folio-Reset") == Some("1") {
                let id = res
                    .header("X-Folio-Generation")
                    .filter(|v| reset::valid(v))
                    .ok_or("Bad vault version")?;
                Some(id.to_owned())
            } else {
                None
            };
            if self.trash_v1 && self.generation != generation {
                return Err("Vault changed during sync · retry".into());
            }
            self.generation = generation;
            self.pdf_v1 = res.header("X-Folio-PDF") == Some("1");
            self.trash_v1 = res.header("X-Folio-Trash") == Some("1")
        }
        let b = read(res)?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&b)?)
            .map_err(|_| "Invalid WebDAV listing")?;
        if doc.root_element().tag_name().name() != "multistatus" {
            return Err("Invalid DAV root".into());
        }
        let mut children = vec![];
        for r in doc
            .descendants()
            .filter(|n| n.tag_name().name() == "response")
        {
            let val = |key: &str| {
                r.descendants()
                    .find(|n| n.tag_name().name() == key)
                    .and_then(|n| n.text())
                    .unwrap_or("")
                    .trim()
            };
            let href = val("href").trim_end_matches('/');
            let name = percent_encoding::percent_decode_str(href.rsplit('/').next().unwrap_or(""))
                .decode_utf8()?;
            if !safe(&name) {
                continue;
            }
            let rel = format!("{path}{name}");
            if layout::archive(&rel) {
                continue;
            }
            let Ok(remote) = self.url(&path).join(val("href")) else {
                continue;
            };
            let actual = |u: &url::Url| {
                percent_encoding::percent_decode_str(u.path().trim_end_matches('/'))
                    .decode_utf8_lossy()
                    .into_owned()
            };
            if remote.origin() != self.base.origin() || actual(&remote) != actual(&self.url(&rel)) {
                continue;
            }
            if r.descendants().any(|n| n.tag_name().name() == "collection") {
                if self.dirs.insert(rel.clone()) {
                    children.push(rel)
                }
            } else if allowed(Path::new(&rel)) {
                if self.files.len() > 5000 {
                    return Err("Use a smaller vault folder".into());
                }
                self.files.insert(rel, val("getetag").to_owned());
            }
        }
        drop(doc);
        drop(b);
        for sub in children {
            self.index(&sub, depth + 1)?
        }
        Ok(())
    }
    fn send(&mut self, p: &str, body: impl Read, len: u64, etag: Option<&str>) -> R<String> {
        for (i, _) in p.match_indices('/') {
            let dir = &p[..i];
            if !self.dirs.contains(dir) {
                let res = self.req("MKCOL", dir).call().map_err(network)?;
                if res.status() != 201 {
                    return Err("Could not create DAV folder".into());
                }
                self.dirs.insert(dir.to_string());
            }
        }
        let req = self
            .req("PUT", p)
            .set("Content-Type", "application/octet-stream");
        let req = match etag {
            None => req.set("If-None-Match", "*"),
            Some(tag)
                if tag.starts_with('"') && tag.ends_with('"') && !tag.contains(['\n', '\r']) =>
            {
                req.set("If-Match", tag)
            }
            _ => return Err("Server needs strong ETags for updates".into()),
        };
        let res = req
            .set("Content-Length", &len.to_string())
            .send(body)
            .map_err(network)?;
        if !matches!(res.status(), 200 | 201 | 204) {
            return Err("Unexpected PUT response".into());
        }
        Ok(res.header("ETag").unwrap_or("").to_string())
    }
}
fn connect(cfg: &Value) -> R<Dav> {
    let mut base = endpoint(&cfg["url"])?;
    if !base.path().ends_with('/') {
        base.path_segments_mut()
            .map_err(|_| "Invalid path")?
            .push("");
    }
    let user = required(cfg, "username")?;
    let auth = format!(
        "Basic {}",
        STANDARD.encode(format!("{user}:{}", required(cfg, "password")?))
    );
    Ok(Dav {
        agent: client(),
        base,
        auth,
        files: BTreeMap::new(),
        generation: None,
        trash_v1: false,
        pdf_v1: false,
        dirs: BTreeSet::new(),
    })
}
pub(super) fn probe(cfg: &Value) -> R<String> {
    let dav = connect(cfg)?;
    let res = dav
        .req("PROPFIND", "")
        .set("Depth", "0")
        .set("Content-Type", "application/xml")
        .timeout(Duration::from_secs(20))
        .send_string(r#"<propfind xmlns="DAV:"><prop><resourcetype/></prop></propfind>"#)
        .map_err(network)?;
    if res.status() != 207 {
        return Err("Expected a WebDAV folder at this URL".into());
    }
    let data = read(res)?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&data)?)
        .map_err(|_| "Invalid WebDAV listing")?;
    if !doc.root_element().has_tag_name(("DAV:", "multistatus"))
        || !doc
            .descendants()
            .any(|n| n.has_tag_name(("DAV:", "collection")))
    {
        return Err("The URL must point to a WebDAV folder".into());
    }
    Ok("Connected. Choose Save & sync to exchange notes.".into())
}
pub(super) const UNCHANGED: &str = "Sent 0 · Received 0 · Review 0 · Skipped 0";
pub(super) fn sync(cfg: &Value) -> R<String> {
    let mut dav = connect(cfg)?;
    let user = required(cfg, "username")?;
    let base = &dav.base;
    let cache = root().join(format!(
        "dav-{}.json",
        &hash(format!("{user}@{base}").as_bytes())[..16]
    ));
    let mut state = jsonfile(&cache)?;
    let prior = trash::load()?;
    prior.check_scope(cfg)?;
    dav.index("", 0)?;
    if reset::changed(cfg, dav.generation.as_deref())? {
        // The live editor must drain its pen writer and reset in-memory state.
        // A command-line worker already holds the exclusive worker lock.
        if std::env::var_os("FOLIO_EDITOR_SYNC").is_none() {
            reset::apply(reset::Mode::Linked, &trash::scope(cfg)?)?;
            return Ok(reset::WORKER_CLEARED.into());
        }
        return Ok(reset::LINKED_RESET.into());
    }
    let mut stale = 0;
    let mut trash_changed = false;
    let bin = if dav.trash_v1 {
        let res = dav
            .req("POST", ".folio-trash")
            .send_json(json!({"version":1,"changes":prior.outbox}))
            .map_err(network)?;
        if res.status() != 200 {
            return Err("Update the Folio Worker before syncing Trash".into());
        }
        let snap: trash::Snapshot = serde_json::from_slice(&read(res)?)?;
        stale = snap.stale.len();
        let bin = trash::accept(snap, cfg, &state, &prior)?;
        // Restoring a server-only note makes it visible after our first PROPFIND.
        trash_changed = prior.pending() || prior.records != bin.records;
        if trash_changed {
            dav.files.clear();
            dav.dirs.clear();
            dav.index("", 0)?;
        }
        bin
    } else {
        if prior.pending() || !prior.records.is_empty() {
            return Err("Sync paused · Update the Worker for Trash support".into());
        }
        prior
    };
    let pdf_on = pdfsync::enabled()?;
    if pdf_on && !dav.pdf_v1 {
        return Err("PDF sync needs Folio Worker 0.5.0".into());
    }
    let mut map = layout::Layout::load()?;
    let remote_names: Vec<_> = dav.files.keys().cloned().collect();
    map.prepare(&remote_names)?;
    let mut names = vec![];
    walk(&notes(), &notes(), &mut names, 0);
    let paths: BTreeSet<_> = names
        .iter()
        .map(|s| map.wire(s).to_owned())
        .chain(remote_names)
        .collect();
    let pdf_books: BTreeSet<_> = paths
        .iter()
        .filter_map(|p| {
            layout::pdf_part(p)
                .filter(|(_, ext)| *ext == "pdf")
                .map(|v| v.0.to_owned())
        })
        .collect();
    let mut layers = vec![];
    let mut disputed = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for p in &paths {
        if !seen.insert(p.to_lowercase()) {
            return Err("Case collision in vault".into());
        }
    }
    let (mut up, mut down, mut conflicts, mut skipped) = (0, 0, 0, 0);
    // An original must be durable before the corresponding editable file.
    // Resolve the companion first so a conflict also pauses its previews.
    let mut paths: Vec<_> = paths.into_iter().collect();
    paths.sort_by_key(|p| match layout::pdf_part(p) {
        Some((_, "pdf")) => 0,
        Some(_) => 1,
        None => 2,
    });
    for p in paths {
        if disputed.contains(&trash::identity(&p)) || bin.blocked(&trash::identity(&p)) {
            continue;
        }
        let local_name = map.local(&p);
        if map.wire(local_name) != p {
            return Err("Reserved Folio folder collision".into());
        }
        layout::check(&notes(), local_name)?;
        let path = notes().join(local_name);
        if !pdf_on
            && trash::identity(&p)
                .strip_prefix("b:")
                .is_some_and(|id| pdf_books.contains(id))
        {
            continue;
        }
        if let Some((_, ext)) = layout::pdf_part(&p) {
            if !dav.pdf_v1 {
                continue;
            }
            if ext == "pdf" {
                let dir = sync_original(&mut dav, &path, &p, &mut state)?;
                up += (dir == 1) as i32;
                down += (dir == 2) as i32;
                continue;
            }
            layers.push(p.clone());
        } else if p.to_lowercase().ends_with(".folio") {
            continue;
        }
        let old = &state[&p];
        let base = old["hash"].as_str();
        if fs::metadata(&path).is_ok_and(|m| m.len() > CAP) {
            skipped += 1;
            continue;
        }
        let local = if path.try_exists()? {
            Some(fs::read(&path)?)
        } else {
            None
        };
        let lh = local.as_deref().map(hash);
        let tag = dav.files.get(&p).cloned();
        let mut current = tag.clone().unwrap_or_default();
        let mut remote = None;
        let rh = if tag.is_none() {
            None
        } else if current.starts_with('"') && old["etag"] == current && base.is_some() {
            base.map(String::from)
        } else {
            let res = dav.req("GET", &p).call().map_err(network)?;
            if res.status() != 200 {
                return Err("Unexpected GET response".into());
            }
            if res
                .header("Content-Length")
                .and_then(|n| n.parse::<u64>().ok())
                .is_some_and(|s| s > CAP)
            {
                skipped += 1;
                continue;
            }
            current = res.header("ETag").unwrap_or("").to_string();
            let bytes = layout::localize(&p, read(res)?);
            let sum = hash(&bytes);
            remote = Some(bytes);
            Some(sum)
        };
        if lh.is_none() && base.is_some() && remote.is_none() && tag.is_some() {
            let res = dav.req("GET", &p).call().map_err(network)?;
            current = res.header("ETag").unwrap_or("").to_string();
            remote = Some(layout::localize(&p, read(res)?));
        }
        let effective = remote.as_deref().map(hash).or(rh);
        let sum = if lh == effective {
            lh
        } else if effective.is_none() || effective.as_deref() == base && lh.is_some() {
            current = dav.send(
                &p,
                local.as_deref().ok_or("Local file unavailable")?,
                local.as_ref().unwrap().len() as u64,
                tag.as_ref().map(|_| current.as_str()),
            )?;
            up += 1;
            lh
        } else if lh.is_none() || lh.as_deref() == base {
            let bytes = remote.as_deref().ok_or("Remote changed · retry")?;
            let _guard = file_lock(".folio-edit.lock")?;
            if path.try_exists()? != local.is_some()
                || local.is_some() && hash(&fs::read(&path)?) != lh.clone().unwrap()
            {
                return Err("Edited during sync · retry".into());
            }
            if let Some(data) = local {
                put(&root().join("history").join(&p), &data)?
            }
            put(&path, bytes)?;
            down += 1;
            effective
        } else {
            // First collision or concurrent edits. Store each distinct incoming revision once.
            let file = root()
                .join("review")
                .join(&effective.as_ref().unwrap()[..12])
                .join(&p);
            if !file.exists() {
                put(&file, remote.as_deref().ok_or("Conflict · retry")?)?
            }
            if layout::pdf_part(&p).is_some() {
                disputed.insert(trash::identity(&p));
            }
            conflicts += 1;
            continue;
        };
        state[&p] = json!({"hash":sum,"etag":current});
    }
    put(&cache, &serde_json::to_vec(&state)?)?;
    let mut restored = false;
    if !layers.is_empty() {
        let _edit = file_lock(".folio-edit.lock")?;
        let _books = file_lock(".folio-books.lock")?;
        let file = root().join("folio-v2-mirror.json");
        let mut mirror = jsonfile(&file)?;
        for wire in layers {
            if disputed.contains(&trash::identity(&wire)) || state[&wire]["hash"].as_str().is_none()
            {
                continue;
            }
            if pdfsync::receive(&map, &wire, &mut mirror)? {
                restored = true;
                let id = layout::pdf_part(&wire).unwrap().0;
                put(&root().join("pdf-reload").join(id), b"1")?;
            }
        }
        if restored {
            put(&file, &serde_json::to_vec(&mirror)?)?;
        }
    }
    if stale > 0 {
        return Ok(format!(
            "Kept newer Trash state for {stale} item(s) · Review Trash"
        ));
    }
    if trash_changed && conflicts == 0 && skipped == 0 {
        return Ok(format!("Trash synced · Sent {up} · Received {down}"));
    }
    if (up, down, conflicts, skipped) == (0, 0, 0, 0) {
        return Ok(if restored {
            "Notebook restored from vault"
        } else {
            UNCHANGED
        }
        .into());
    }
    Ok(format!(
        "Sent {up} · Received {down} · Review {conflicts} · Skipped {skipped}"
    ))
}

// Folio originals never change under an existing ID. Stream both directions
// so a large PDF does not require two additional full copies in Scribe RAM.
fn sync_original(dav: &mut Dav, path: &Path, wire: &str, state: &mut Value) -> R<u8> {
    let info = fs::metadata(path).ok();
    let prior = &state[wire];
    let tag = dav.files.get(wire).cloned();
    let mut direction = 0;
    let (digest, etag) = if let Some(ref info) = info {
        if info.len() > pdfsync::LIMIT {
            return Err("PDF exceeds 64 MiB".into());
        }
        let modified = info.modified()?.duration_since(UNIX_EPOCH)?.as_millis() as u64;
        if tag
            .as_ref()
            .is_some_and(|v| !v.is_empty() && prior["etag"] == *v)
            && prior["size"] == info.len()
            && prior["modified"] == modified
        {
            return Ok(0);
        }
        let sum = pdfsync::digest(path)?;
        let etag = if let Some(t) = tag {
            if prior["etag"] != t || prior["hash"] != sum {
                let res = dav.req("GET", wire).call().map_err(network)?;
                if pdfsync::stream_digest(res.into_reader().take(pdfsync::LIMIT + 1))? != sum {
                    return Err("Original PDF changed · import it as a new notebook".into());
                }
            }
            t
        } else {
            direction = 1;
            dav.send(wire, fs::File::open(path)?, info.len(), None)?
        };
        (sum, etag)
    } else {
        let res = dav.req("GET", wire).call().map_err(network)?;
        if res.status() != 200 {
            return Err("Missing original PDF".into());
        }
        let size = res.header("Content-Length").and_then(|s| s.parse().ok());
        let etag = res.header("ETag").unwrap_or("").to_owned();
        direction = 2;
        (pdfsync::copy(res.into_reader(), path, size)?, etag)
    };
    let info = fs::metadata(path)?;
    state[wire] = json!({"hash":digest,"etag":etag,"size":info.len(),"modified":info.modified()?.duration_since(UNIX_EPOCH)?.as_millis() as u64});
    Ok(direction)
}

// Only a Folio reset endpoint with the expected protocol, generation and
// confirmation ID can authorize this action. Probing never erases anything.
fn receipt(response: ureq::Response) -> R<Value> {
    if !matches!(response.status(), 200 | 202) || response.header("X-Folio-Reset") != Some("1") {
        return Err("Update your Folio Worker to 0.6.0".into());
    }
    let v: Value = serde_json::from_reader(response.into_reader().take(2048))?;
    if v["version"] != 1
        || !v["generation"].as_str().is_some_and(reset::valid)
        || !v["pending"].is_boolean()
        || (v["generation"] != reset::INITIAL && !v["request"].as_str().is_some_and(reset::valid))
    {
        return Err("Invalid vault reset response".into());
    }
    Ok(v)
}
pub fn reset_version(cfg: &Value) -> R<String> {
    let dav = connect(cfg)?;
    let res = dav
        .req("GET", ".folio-reset")
        .timeout(Duration::from_secs(16))
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(404 | 405, _) => {
                Box::<dyn std::error::Error>::from("Update your Folio Worker to 0.6.0")
            }
            other => network(other),
        })?;
    let data = receipt(res)?;
    if data["pending"] == true {
        return Err("R2 cleanup pending · sync again later".into());
    }
    Ok(data["generation"].as_str().unwrap().to_owned())
}
pub fn reset_shared(cfg: &Value, prior: &str) -> R<String> {
    // Persist the authenticated pre-reset link before POST, even on a new
    // client. A lost response must leave the old generation detectable.
    if reset_version(cfg)? != prior || reset::changed(cfg, Some(prior))? {
        return Err("Vault changed · sync before resetting".into());
    }
    let dav = connect(cfg)?;
    let request = hash(unique().as_bytes())[..32].to_owned();
    for _ in 0..6 {
        let result = dav
            .req("POST", ".folio-reset")
            .set("If-Match", &format!("\"{prior}\""))
            .set("Content-Type", "application/json")
            .timeout(Duration::from_secs(35))
            .send_json(json!({"version":1,"confirm":"ERASE SHARED VAULT","request":request}))
            .map_err(|_| "Reset unconfirmed · sync to check R2")?;
        let data = receipt(result)?;
        if data["request"] != request
            || data["generation"] == prior
            || data["generation"] == reset::INITIAL
        {
            return Err("Unexpected reset receipt · sync to check R2".into());
        }
        if data["pending"] == false {
            return Ok(data["generation"].as_str().unwrap().to_owned());
        }
    }
    Err("R2 cleanup pending · sync again later".into())
}

// Only query the collection properties. Never exchange notes or the trash journal here.
pub(super) fn capabilities(cfg: &Value) -> R<&'static str> {
    let dav = connect(cfg)?;
    let response = dav
        .req("PROPFIND", "")
        .set("Depth", "0")
        .set("Content-Type", "application/xml")
        .timeout(Duration::from_secs(12))
        .send_string(r#"<propfind xmlns="DAV:"><prop><resourcetype/></prop></propfind>"#)
        .map_err(network)?;
    if response.status() != 207 {
        return Err("WebDAV check failed".into());
    }
    let supported = ["X-Folio-Trash", "X-Folio-PDF", "X-Folio-Reset"]
        .iter()
        .all(|key| response.header(key) == Some("1"));
    let _ = read(response)?;
    Ok(if supported {
        "Folio protocol 1"
    } else {
        "Basic WebDAV"
    })
}
