// Keep DAV identities and their revision history stable while projecting
// readable paths in the local Obsidian vault.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const ARCHIVE: &str = "Archive/Folio";
#[derive(Default, Serialize, Deserialize)]
pub struct Layout {
    folders: BTreeMap<String, String>,
    names: BTreeMap<String, String>,
    #[serde(skip)]
    reverse: BTreeMap<String, String>,
    #[serde(skip)]
    dirty: bool,
}
fn file() -> PathBuf {
    root().join("folio-layout.json")
}
pub fn archive(path: &str) -> bool {
    path == ARCHIVE || path.starts_with("Archive/Folio/")
}
fn valid(path: &str) -> bool {
    path.split('/').all(dav::safe) && path.len() <= 1000
}
pub fn check(base: &Path, path: &str) -> R<()> {
    if !valid(path) {
        return Err("Invalid vault path".into());
    }
    let mut p = base.to_owned();
    for part in path.split('/') {
        p.push(part);
        if p.is_symlink() {
            return Err("Move symlinks out of the Folio folders".into());
        }
    }
    Ok(())
}
pub fn prune(dir: &Path, stop: &Path) {
    let mut p = dir;
    while p != stop && p.starts_with(stop) && !p.is_symlink() && fs::remove_dir(p).is_ok() {
        let Some(up) = p.parent() else { break };
        p = up;
    }
}
fn title(s: &str) -> String {
    let mut t = store::slug(s).replace(['#', '^', '%', '[', ']'], "-");
    while t.len() > 140 {
        t.pop();
    }
    let name = t.trim_matches([' ', '.']);
    if name.is_empty() || name.eq_ignore_ascii_case("Files") {
        "Notebook".into()
    } else {
        name.into()
    }
}
pub fn index_title(path: &str) -> Option<(&str, &str)> {
    let stem = path.strip_prefix("Notebooks/")?.strip_suffix(".md")?;
    if stem.contains('/') {
        return None;
    }
    stem.rsplit_once(" · ")
        .filter(|(_, id)| trash::generated(id))
        .or_else(|| stem.rsplit_once(" - ").filter(|(_, id)| legacy_id(id)))
}
fn legacy_id(id: &str) -> bool {
    let mut parts = id.split('-');
    [8, 6, 4].into_iter().enumerate().all(|(i, n)| {
        parts.next().is_some_and(|p| {
            p.len() == n
                && p.bytes()
                    .all(|c| c.is_ascii_digit() || i == 2 && matches!(c, b'a'..=b'f'))
        })
    }) && parts.next().is_none()
}
pub fn ink(path: &str) -> Option<(&str, &str, &str)> {
    let (stem, ext) = path.strip_prefix("Ink/HTMD_")?.rsplit_once('.')?;
    let (id, n) = stem.split_once('_')?;
    if !matches!(ext, "svg" | "png")
        || !trash::generated(id)
        || n.len() > 40
        || !n
            .split('_')
            .all(|v| !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    Some((id, n, ext))
}
pub fn pdf_part(path: &str) -> Option<(&str, &str)> {
    let (id, ext) = path.strip_prefix("FolioPDF/")?.rsplit_once('.')?;
    (trash::generated(id) && matches!(ext, "pdf" | "folio")).then_some((id, ext))
}
pub fn page(n: &str, ext: &str) -> String {
    format!("Pages/Page-{n:0>3}.{ext}")
}
pub fn localize(wire: &str, bytes: Vec<u8>) -> Vec<u8> {
    let Some((_, id)) = index_title(wire) else {
        return bytes;
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return bytes;
    };
    if !text.contains("![[Ink/HTMD_") {
        return bytes;
    }
    let mut rest = text;
    let mut out = String::new();
    while let Some((a, b)) = rest.split_once("![[Ink/HTMD_") {
        out.push_str(a);
        if let Some((stem, tail)) = b.split_once("]]") {
            if let Some((_, n, ext)) = ink(&format!("Ink/HTMD_{stem}")).filter(|p| p.0 == id) {
                out.push_str(&format!("![]({})", page(n, ext)));
                rest = tail;
                continue;
            }
        }
        out.push_str("![[Ink/HTMD_");
        rest = b;
    }
    out.push_str(rest);
    out.into_bytes()
}
impl Layout {
    pub fn load() -> R<Self> {
        if !file().try_exists()? {
            return Ok(Self::default());
        }
        let mut map: Self = serde_json::from_slice(&fs::read(file())?)?;
        for (key, name) in &map.names {
            if !valid(key)
                || !valid(name)
                || !name.starts_with("Folio/")
                || map.reverse.insert(name.clone(), key.clone()).is_some()
            {
                return Err("Invalid Folio layout index".into());
            }
        }
        if map.folders.values().any(|v| !dav::safe(v)) {
            return Err("Invalid notebook folder".into());
        }
        Ok(map)
    }
    pub fn save(&mut self) -> R<()> {
        if self.dirty {
            put(&file(), &serde_json::to_vec(self)?)?;
            self.dirty = false;
        }
        Ok(())
    }
    pub fn local<'a>(&'a self, wire: &'a str) -> &'a str {
        self.names.get(wire).map(String::as_str).unwrap_or(wire)
    }
    pub fn wire<'a>(&'a self, name: &'a str) -> &'a str {
        self.reverse.get(name).map(String::as_str).unwrap_or(name)
    }
    pub fn title(&self, id: &str) -> Option<&str> {
        self.folders.get(id).map(String::as_str)
    }
    pub fn index(&self, id: &str) -> Option<&str> {
        self.names
            .keys()
            .find(|k| index_title(k).is_some_and(|v| v.1 == id))
            .map(String::as_str)
    }
    pub fn known(&self, name: &str) -> bool {
        self.reverse.contains_key(name)
    }
    pub fn register(&mut self, wire: &str) -> R<String> {
        if self.names.contains_key(wire) {
            return Ok(self.local(wire).to_string());
        }
        let (id, label, part) = if let Some((title, id)) = index_title(wire) {
            (id, title, None)
        } else if let Some((id, n, ext)) = ink(wire) {
            (id, "Unfiled", Some(page(n, ext)))
        } else if let Some((id, ext)) = pdf_part(wire) {
            (
                id,
                "Document",
                Some(
                    if ext == "pdf" {
                        "Original.pdf"
                    } else {
                        "Pages/Annotations.folio"
                    }
                    .into(),
                ),
            )
        } else {
            return Ok(wire.into());
        };
        if !valid(wire) {
            return Err("Invalid source path".into());
        }
        if !self.folders.contains_key(id) {
            let base = title(label);
            let mut dir = base.clone();
            let mut n = 1;
            while self
                .folders
                .values()
                .any(|s| s.to_lowercase() == dir.to_lowercase())
                || notes().join("Folio").join(&dir).try_exists()?
                || notes().join(ARCHIVE).join(&dir).try_exists()?
            {
                n += 1;
                dir = format!("{base} ({n})");
            }
            self.folders.insert(id.into(), dir);
        }
        let dir = &self.folders[id];
        let part = part.unwrap_or_else(|| format!("{dir}.md"));
        let mut name = format!("Folio/{dir}/{part}");
        if self.reverse.contains_key(&name) || notes().join(&name).try_exists()? {
            let (stem, ext) = name.rsplit_once('.').unwrap();
            name = format!("{stem}-{}.{ext}", &hash(wire.as_bytes())[..8]);
            if self.reverse.contains_key(&name) || notes().join(&name).try_exists()? {
                return Err("Vault filename collision".into());
            }
        }
        check(&notes(), &name)?;
        self.names.insert(wire.into(), name.clone());
        self.reverse.insert(name.clone(), wire.into());
        self.dirty = true;
        Ok(name)
    }
    // Register titles first. Commit the mapping before each move so that
    // even an interruption between the MD and its pages can be replayed.
    pub fn prepare(&mut self, paths: &[String]) -> R<()> {
        for s in paths
            .iter()
            .filter(|s| index_title(s).is_some())
            .chain(paths.iter().filter(|s| index_title(s).is_none()))
        {
            self.register(s)?;
        }
        self.save()?;
        Ok(())
    }
    pub fn migrate() -> R<Self> {
        let mut map = Self::load()?;
        let mut old = vec![];
        for dir in ["Ink", "Notebooks", "FolioPDF"] {
            let d = notes().join(dir);
            if !d.is_symlink() {
                walk(&d, &notes(), &mut old, 0);
            }
        }
        old.sort();
        if old.is_empty() {
            return Ok(map);
        }
        map.prepare(&old)?;
        let state_file = root().join("folio-v2-mirror.json");
        let mut state = jsonfile(&state_file)?;
        let mut changed = false;
        for wire in old {
            let name = map.local(&wire);
            if name == wire {
                continue;
            }
            check(&notes(), name)?;
            let from = notes().join(&wire);
            let dst = notes().join(name);
            if dst.try_exists()? {
                return Err(format!("Both vault paths exist · {wire}").into());
            }
            if index_title(&wire).is_some() {
                let old = fs::read(&from)?;
                let before = hash(&old);
                let data = localize(&wire, old);
                if before != hash(&data) {
                    put(
                        &root().join("history/layout").join(&wire),
                        &fs::read(&from)?,
                    )?;
                    put(&from, &data)?;
                    if state["owned"][&wire] == before {
                        state["owned"][&wire] = json!(hash(&data));
                        changed = true;
                    }
                }
            }
            fs::create_dir_all(dst.parent().unwrap())?;
            fs::rename(&from, dst)?;
            prune(from.parent().unwrap(), &notes());
        }
        if changed {
            put(&state_file, &serde_json::to_vec(&state)?)?;
        }
        Ok(map)
    }
}
