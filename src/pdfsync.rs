// One editable companion per notebook. PDF books also need an immutable original.
// Navigation is device-local. Only a page whose ink changed needs rendering.
use super::*;
use std::io::Write;
pub const LIMIT: u64 = 64 * 1024 * 1024;
pub fn enabled() -> R<bool> {
    Ok(jsonfile(&root().join("folio.json"))?["sync_pdfs"] == true)
}
pub fn digest(path: &Path) -> R<String> {
    stream_digest(fs::File::open(path)?)
}
pub fn stream_digest(mut input: impl Read) -> R<String> {
    let mut h = Sha256::new();
    let mut buf = [0u8; 32768];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(h))
}
fn hex(h: Sha256) -> String {
    h.finalize().iter().map(|v| format!("{v:02x}")).collect()
}
pub fn copy(mut from: impl Read, dest: &Path, expected: Option<u64>) -> R<String> {
    let size = expected.unwrap_or(LIMIT);
    if size > LIMIT {
        return Err("PDF exceeds 64 MiB".into());
    }
    #[cfg(feature = "kindle")]
    reserve_storage(size)?;
    fs::create_dir_all(dest.parent().ok_or("PDF destination")?)?;
    let temp = dest.with_file_name(format!(".pdf-{}.tmp", unique()));
    let mut out = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)?;
    let result = (|| -> R<String> {
        let mut buf = [0u8; 32768];
        let mut h = Sha256::new();
        let mut len = 0u64;
        loop {
            let n = from.read(&mut buf)?;
            if n == 0 {
                break;
            }
            len += n as u64;
            if len > size {
                return Err("Unexpected PDF size".into());
            }
            h.update(&buf[..n]);
            out.write_all(&buf[..n])?;
        }
        if len == 0 || size != len && expected.is_some() {
            return Err("Incomplete PDF transfer".into());
        }
        out.sync_all()?;
        drop(out);
        if dest.try_exists()? {
            return Err("PDF already exists".into());
        }
        fs::rename(&temp, dest)?;
        Ok(hex(h))
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
pub fn encode(b: &Book) -> R<Vec<u8>> {
    let mut stable = b.clone();
    stable.pos = 0;
    for p in &mut stable.pages {
        p.active = 0;
    }
    let data = serde_json::to_vec(&stable)?;
    if data.len() as u64 > CAP {
        return Err("Notebook data exceeds 16 MiB".into());
    }
    Ok(data)
}
pub fn keys(id: &str) -> (String, String) {
    (format!("FolioPDF/{id}.pdf"), format!("FolioPDF/{id}.folio"))
}
pub fn original(b: &Book, map: &mut layout::Layout) -> R<()> {
    let (original, layer) = keys(&b.id);
    let dst = notes().join(map.register(&original)?);
    map.register(&layer)?;
    map.save()?;
    let src = root().join("documents").join(&b.pdf);
    if fs::metadata(&src)?.len() > LIMIT {
        return Err("PDF exceeds 64 MiB · kept locally".into());
    }
    if !dst.try_exists()? {
        let h = copy(fs::File::open(&src)?, &dst, Some(fs::metadata(&src)?.len()))?;
        if !b.pdf.starts_with(&h[..24]) {
            return Err("Original PDF changed".into());
        }
    }
    Ok(())
}
// These hashes identify generated files, even if someone edits the Markdown
// or preview in Obsidian before a peer pulls the notebook for the first time.
#[derive(serde::Deserialize)]
struct Assets {
    #[serde(default)]
    folio_notebook: u8,
    folio_assets: std::collections::BTreeMap<String, (String, Option<String>)>,
}
pub fn publish(b: &Book, map: &layout::Layout, state: &mut Value, assets: &Value) -> R<()> {
    let (_, layer) = keys(&b.id);
    let mut data = encode(b)?;
    let native = hash(&data);
    data.pop();
    if b.pdf.is_empty() {
        // Older editors reject layered companions rather than flattening them.
        data.extend_from_slice(if b.layered {
            br#","folio_notebook":2"#
        } else {
            br#","folio_notebook":1"#
        });
    }
    data.extend_from_slice(br#","folio_assets":"#);
    serde_json::to_writer(&mut data, assets)?;
    data.push(b'}');
    if data.len() as u64 > CAP {
        return Err("Notebook data exceeds 16 MiB".into());
    }
    store::write_owned(&mut state["owned"], &layer, map.local(&layer), &data)?;
    state[&b.id]["native"] = json!(native);
    Ok(())
}
// Install a PDF only as a complete pair. Never apply a partial download,
// a renamed original, a foreign book ID or an unexpected page mapping.
pub fn receive(map: &layout::Layout, wire: &str, state: &mut Value) -> R<bool> {
    let Some((id, "folio")) = layout::pdf_part(wire) else {
        return Ok(false);
    };
    let path = notes().join(map.local(wire));
    let original = notes().join(map.local(&keys(id).0));
    if !path.is_file() || trash::blocked(&trash::book_key(id))? {
        return Ok(false);
    }
    let native = root().join("books").join(format!("{id}.json"));
    let sum = digest(&path)?;
    if state["owned"][wire] == sum && native.is_file() {
        return Ok(false);
    }
    if fs::metadata(&path)?.len() > CAP {
        return Err("Notebook too large".into());
    }
    let mut incoming = Book::load(&path)?;
    let assets: Assets = serde_json::from_slice(&fs::read(&path)?)?;
    let incoming_hash = hash(&encode(&incoming)?);
    let pdf = !incoming.pdf.is_empty();
    if pdf && (!enabled()? || !original.is_file()) {
        return Ok(false);
    }
    if incoming.id != id
        || incoming.demo
        || (!pdf
            && (assets.folio_notebook != if incoming.layered { 2 } else { 1 }
                || original.try_exists()?))
        || (pdf
            && (assets.folio_notebook != 0
                || incoming.pdf != format!("{}.pdf", &digest(&original)?[..24])))
        || incoming.pages.len() > 20000
        || incoming
            .pages
            .iter()
            .enumerate()
            .any(|(n, p)| p.pdf.is_some_and(|page| !pdf || page != n))
    {
        return Err("Notebook identity or pages do not match".into());
    }
    let dest = root().join("documents").join(&incoming.pdf);
    if pdf && !dest.try_exists()? {
        copy(
            fs::File::open(&original)?,
            &dest,
            Some(fs::metadata(&original)?.len()),
        )?;
    }
    // A newly received layered page should open on a visible drawing layer.
    if incoming.layered {
        for p in &mut incoming.pages {
            let i = (0..=p.layers.len()).rev().find(|&i| !p.layer(i).hidden);
            p.active = i.unwrap_or(0);
        }
    }
    if native.try_exists()? {
        let mut old = Book::load(&native)?;
        if old.pdf != incoming.pdf {
            return Err("PDF identity collision".into());
        }
        incoming.pos = old.pos.min(incoming.pages.len() - 1);
        for (p, prior) in incoming.pages.iter_mut().zip(&old.pages) {
            if prior.layers.len() != p.layers.len() {
                continue;
            }
            p.active = prior.active.min(p.layers.len());
            if p.layer(p.active).hidden {
                let first = p.stack().position(|l| !l.hidden).unwrap_or_default();
                p.active = first;
            }
        }
        let current = hash(&encode(&old)?);
        if current != incoming_hash && state[id]["native"] != current {
            old.id = unique();
            old.title = format!("Recovered · {}", old.title);
            put(
                &root().join("books").join(format!("{}.json", old.id)),
                &serde_json::to_vec(&old)?,
            )?;
        }
    }
    put(&native, &serde_json::to_vec(&incoming)?)?;
    state["owned"][wire] = json!(sum);
    state[id]["native"] = json!(incoming_hash);
    state[id]["shared"] = json!(pdf);
    for (k, (checksum, version)) in assets.folio_assets {
        if (layout::index_title(&k).is_some_and(|v| v.1 == id)
            || layout::ink(&k).is_some_and(|v| v.0 == id))
            && map.local(&k) != k
            && checksum.len() == 64
        {
            state["owned"][&k] = json!(checksum);
            if let Some(ver) = version {
                state["versions"][&k] = json!(ver);
            }
        }
    }
    let index = map.index(id);
    if let Some(index) = index {
        state[id]["index"] = json!(index);
    }
    Ok(true)
}
