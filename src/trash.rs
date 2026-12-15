// A durable local outbox. Record the intended state before renaming anything.
// Startup repeats interrupted moves. Archive/Folio is excluded from DAV.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const DAY: u64 = 86_400_000;
pub const WINDOW: u64 = 30 * DAY;
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Record {
    pub key: String,
    pub rev: String,
    pub deleted: u64,
    pub title: String,
    #[serde(default)]
    pub expired: bool,
}
impl Record {
    pub fn gone(&self, now: u64) -> bool {
        self.expired || self.deleted != 0 && now.saturating_sub(self.deleted) >= WINDOW
    }
    pub fn visible(&self, now: u64) -> bool {
        self.deleted != 0 && !self.gone(now)
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Change {
    pub base: String,
    #[serde(flatten)]
    pub record: Record,
}
#[derive(Default, Serialize, Deserialize)]
pub struct Bin {
    #[serde(default)]
    pub scope: String,
    pub records: BTreeMap<String, Record>,
    pub outbox: Vec<Change>,
}
#[derive(Deserialize)]
pub struct Snapshot {
    pub version: u8,
    pub entries: Vec<Record>,
    pub stale: Vec<String>,
}
fn file() -> PathBuf {
    root().join("trash-v1.json")
}
fn folder(k: &str) -> PathBuf {
    root().join("trash").join(hash(k.as_bytes()))
}
pub fn book_key(id: &str) -> String {
    format!("b:{id}")
}
pub fn generated(id: &str) -> bool {
    id == "loop"
        || id
            .strip_prefix("example")
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
        || id.split('-').count() == 3
            && id.split('-').all(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            })
}
pub fn identity(path: &str) -> String {
    if let Some(id) = layout::index_title(path)
        .map(|p| p.1)
        .or_else(|| layout::ink(path).map(|p| p.0))
        .or_else(|| layout::pdf_part(path).map(|p| p.0))
    {
        return book_key(id);
    }
    format!("f:{path}")
}
fn upgrade(key: &str) -> String {
    key.strip_prefix("f:")
        .map(identity)
        .unwrap_or_else(|| key.into())
}
fn valid(k: &str) -> bool {
    if let Some(id) = k.strip_prefix("b:") {
        return validid(id) && generated(id);
    }
    k.strip_prefix("f:").is_some_and(|p| {
        p.split('/').all(dav::safe) && dav::allowed(Path::new(p)) && identity(p) == k
    })
}
pub(crate) fn scope(cfg: &Value) -> R<String> {
    let mut url = endpoint(&cfg["url"])?;
    if !url.path().ends_with('/') {
        url.path_segments_mut().map_err(|_| "Bad URL")?.push("");
    }
    Ok(hash(
        format!("{}@{}", required(cfg, "username")?, url).as_bytes(),
    ))
}
pub fn load() -> R<Bin> {
    if !file().try_exists()? {
        return Ok(Bin::default());
    }
    let mut state: Bin = serde_json::from_slice(&fs::read(file())?)?;
    // A previous client could have trashed only the date-format index.
    for key in state.records.keys().cloned().collect::<Vec<_>>() {
        let new = upgrade(&key);
        if new != key {
            let mut r = state.records.remove(&key).unwrap();
            r.key = new.clone();
            state.records.entry(new).or_insert(r);
        }
    }
    for change in &mut state.outbox {
        change.record.key = upgrade(&change.record.key);
    }
    if state.records.iter().any(|(k, e)| k != &e.key || !valid(k)) {
        return Err("Invalid local Trash index".into());
    }
    Ok(state)
}
pub fn blocked(k: &str) -> R<bool> {
    Ok(load()?.blocked(k))
}
impl Bin {
    pub fn blocked(&self, k: &str) -> bool {
        self.records.get(k).is_some_and(|e| e.deleted != 0)
    }
    pub fn save(&self) -> R<()> {
        put(&file(), &serde_json::to_vec(self)?)
    }
    pub fn pending(&self) -> bool {
        !self.outbox.is_empty()
    }
    pub fn check_scope(&self, cfg: &Value) -> R<()> {
        if !self.scope.is_empty() && self.scope != scope(cfg)? {
            return Err("Trash belongs to a different WebDAV folder".into());
        }
        Ok(())
    }
    fn change(&mut self, key: &str, title: &str, restore: bool, now: u64) -> R<()> {
        if !valid(key) {
            return Err("Unsupported Trash item".into());
        }
        let old = self.records.get(key);
        if restore && !old.is_some_and(|r| r.visible(now)) {
            return Err("Recovery period ended".into());
        }
        if !restore && self.blocked(key) {
            return Err("Already in Trash".into());
        }
        let base = old.map(|e| e.rev.clone()).unwrap_or_default();
        let rev =
            hash(format!("{}:{}:{}:{}", unique(), key, base, now).as_bytes())[..32].to_string();
        let record = Record {
            key: key.into(),
            rev,
            deleted: if restore { 0 } else { now },
            title: title.chars().take(190).collect(),
            expired: false,
        };
        self.outbox.push(Change {
            base,
            record: record.clone(),
        });
        self.records.insert(key.into(), record);
        Ok(())
    }
}
fn move_file(from: &Path, to: &Path) -> R<()> {
    if !from.try_exists()? {
        return Ok(());
    }
    if fs::symlink_metadata(from)?.file_type().is_symlink() {
        return Err("Cannot move a linked file".into());
    }
    if to.try_exists()? {
        if hash(&fs::read(from)?) == hash(&fs::read(to)?) {
            fs::remove_file(from)?;
            return Ok(());
        }
        return Err("Another revision exists at the recovery path".into());
    }
    fs::create_dir_all(to.parent().ok_or("Missing folder")?)?;
    fs::rename(from, to)?;
    Ok(())
}
fn preserve(path: &Path, rel: &str, rev: &str) -> R<()> {
    let data = fs::read(path)?;
    let dest = notes()
        .join("Recovered")
        .join(format!(
            "{}-{}",
            &hash(rev.as_bytes())[..8],
            &hash(&data)[..12]
        ))
        .join(rel);
    move_file(path, &dest)
}
// Only files recorded in a private manifest belong to the 30-day archive.
// Never purge a directory in the vault or an edited archive copy.
#[derive(Serialize, Deserialize)]
struct Archived {
    path: String,
    digest: String,
}
type Manifest = BTreeMap<String, Archived>;
fn manifest(key: &str) -> R<Manifest> {
    let p = folder(key).join("archive.json");
    if !p.try_exists()? {
        return Ok(Manifest::new());
    }
    let view: Manifest = serde_json::from_slice(&fs::read(p)?)?;
    for (wire, a) in &view {
        if identity(wire) != key || !a.path.starts_with("Archive/Folio/") {
            return Err("Bad archive entry".into());
        }
        layout::check(&notes(), &a.path)?;
    }
    Ok(view)
}
fn save_manifest(key: &str, view: &Manifest) -> R<()> {
    put(
        &folder(key).join("archive.json"),
        &serde_json::to_vec(view)?,
    )
}
fn archive(key: &str, wire: &str, src: &Path, local: &str) -> R<()> {
    let mut view = manifest(key)?;
    let rel = local
        .strip_prefix("Folio/")
        .filter(|_| key.starts_with("b:"))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Files/{local}"));
    let path = format!("{}/{rel}", layout::ARCHIVE);
    layout::check(&notes(), &path)?;
    if !view.contains_key(wire) {
        if notes().join(&path).try_exists()? {
            return Err("File already exists in Archive/Folio".into());
        }
        view.insert(
            wire.into(),
            Archived {
                path,
                digest: pdfsync::digest(src)?,
            },
        );
        save_manifest(key, &view)?;
    }
    move_file(src, &notes().join(&view[wire].path))
}
fn release(key: &str, r: &Record, map: &layout::Layout) -> R<()> {
    let dir = folder(key);
    if !dir.is_dir() {
        return Ok(());
    }
    if r.deleted == 0 {
        if let Some(id) = key.strip_prefix("b:") {
            move_file(
                &dir.join("book.json"),
                &root().join("books").join(format!("{id}.json")),
            )?;
        }
    }
    let view = manifest(key)?;
    for (wire, a) in &view {
        let src = notes().join(&a.path);
        if !src.try_exists()? {
            continue;
        }
        let local = map.local(wire);
        layout::check(&notes(), local)?;
        let dst = notes().join(local);
        let digest = pdfsync::digest(&src)?;
        if digest != a.digest || !r.expired && dst.try_exists()? && pdfsync::digest(&dst)? != digest
        {
            preserve(&src, local, &r.rev)?;
        } else if r.expired {
            fs::remove_file(&src)?;
        } else {
            move_file(&src, &dst)?;
        }
        layout::prune(src.parent().unwrap(), &notes().join("Archive"));
    }
    if !view.is_empty() {
        save_manifest(key, &Manifest::new())?;
    }
    Ok(())
}
fn migrate_private(bin: &Bin, map: &mut layout::Layout) -> R<()> {
    // Legacy recovery folders are private and named by hash. Only migrate
    // files with a matching identity, including old per-file journal keys.
    let mut todo = vec![];
    if let Ok(dirs) = fs::read_dir(root().join("trash")) {
        for entry in dirs.flatten() {
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let sub = entry.path().join("notes");
            if !sub.is_dir() || sub.is_symlink() {
                continue;
            }
            let mut files = vec![];
            walk(&sub, &sub, &mut files, 0);
            for wire in files {
                let key = identity(&wire);
                if bin.records.contains_key(&key)
                    && (folder(&key) == entry.path()
                        || folder(&format!("f:{wire}")) == entry.path())
                {
                    todo.push((key, sub.join(&wire), wire));
                }
            }
        }
    }
    map.prepare(&todo.iter().map(|v| v.2.clone()).collect::<Vec<_>>())?;
    for (key, path, wire) in todo {
        if layout::index_title(&wire).is_some() {
            let data = fs::read(&path)?;
            let fixed = layout::localize(&wire, data.clone());
            if data != fixed {
                put(&path, &fixed)?;
            }
        }
        archive(&key, &wire, &path, map.local(&wire))?;
    }
    Ok(())
}
// Never trust the title or a remote path to choose a directory to erase.
// Enumerate actual local files, then compare canonical identities.
fn reconcile(bin: &Bin, prior: Option<(&Bin, &Value)>, now: u64) -> R<()> {
    // Old file-only tombstones may own the only copy of a notebook title.
    if !bin.records.is_empty() {
        migrate_private(bin, &mut layout::Layout::load()?)?;
    }
    let map = layout::Layout::migrate()?;
    if bin.records.is_empty() {
        return Ok(());
    }
    let mut files = vec![];
    walk(&notes(), &notes(), &mut files, 0);
    for local in files {
        let rel = map.wire(&local).to_owned();
        let key = identity(&rel);
        if !bin.blocked(&key) {
            continue;
        }
        let r = &bin.records[&key];
        let path = notes().join(&local);
        let exists = manifest(&key)?
            .get(&rel)
            .is_some_and(|a| notes().join(&a.path).exists());
        let mut changed = false;
        if let Some((before, cache)) = prior {
            if !before.blocked(&key) {
                let digest = pdfsync::digest(&path)?;
                changed = cache[&rel]["hash"].as_str() != Some(&digest);
            }
        }
        // An external editor may reuse an expired name. Do not feed that
        // new file to the purger even if our local archive is already gone.
        let reused = r.gone(now) && prior.is_none_or(|(before, _)| before.blocked(&key));
        if exists || changed || reused {
            // A second device may have edited while offline. Never discard that edit.
            // A later restore must fetch the server original, not publish the
            // offline edit over it. Keep the divergent file under Recovered.
            preserve(&path, &local, &r.rev)?;
            continue;
        }
        archive(&key, &rel, &path, &local)?;
        if map.known(&local) {
            layout::prune(path.parent().unwrap(), &notes().join("Folio"));
        }
    }
    for (k, r) in &bin.records {
        if r.deleted == 0 {
            release(k, r, &map)?;
            continue;
        }
        let dir = folder(k);
        if let Some(id) = k.strip_prefix("b:") {
            let path = root().join("books").join(format!("{id}.json"));
            if path.try_exists()? {
                let b = Book::load(&path)?;
                if b.id != id {
                    return Err("Notebook identity mismatch".into());
                }
                // Keep a private editable version of newer offline strokes.
                if !b.demo && b.updated > r.deleted {
                    let mut copy = b.clone();
                    copy.id = unique();
                    copy.title = format!("Recovered · {}", b.title);
                    put(
                        &root().join("books").join(format!("{}.json", copy.id)),
                        &serde_json::to_vec(&copy)?,
                    )?;
                }
                move_file(&path, &dir.join("book.json"))?;
            }
        }
        // A restore on the other device on day 29 may only arrive here on day 31.
        // For paired devices wait for the server to confirm expiry before purging.
        if r.expired && dir.is_dir() {
            release(k, r, &map)?;
            fs::remove_dir_all(&dir)?;
        }
    }
    Ok(())
}
pub fn maintain() -> R<Bin> {
    let _edit = file_lock(".folio-edit.lock")?;
    let _books = file_lock(".folio-books.lock")?;
    let mut state = load()?;
    let now = stamp();
    let mut updated = false;
    for r in state.records.values_mut() {
        if state.scope.is_empty() && !r.expired && r.gone(now) {
            r.expired = true;
            r.title.clear();
            updated = true;
        }
    }
    if updated {
        state.save()?
    }
    reconcile(&state, None, now)?;
    Ok(state)
}
pub fn change(items: &BTreeMap<String, String>, restore: bool) -> R<Bin> {
    let _edit = file_lock(".folio-edit.lock")?;
    let _books = file_lock(".folio-books.lock")?;
    let mut bin = load()?;
    let cfg = jsonfile(&root().join("folio.json"))?;
    if cfg["webdav"]["url"].is_string() && cfg["webdav"]["username"].is_string() {
        bin.check_scope(&cfg["webdav"])?;
        bin.scope = scope(&cfg["webdav"])?;
    }
    let now = stamp();
    for (key, title) in items {
        bin.change(key, title, restore, now)?;
    }
    // Write-ahead index makes interruption between individual moves recoverable.
    bin.save()?;
    reconcile(&bin, None, now)?;
    Ok(bin)
}
pub fn accept(snap: Snapshot, cfg: &Value, cache: &Value, prior: &Bin) -> R<Bin> {
    let _edit = file_lock(".folio-edit.lock")?;
    let _books = file_lock(".folio-books.lock")?;
    if snap.version != 1 {
        return Err("Update the Folio Worker".into());
    }
    let state = load()?;
    if serde_json::to_vec(&state.outbox)? != serde_json::to_vec(&prior.outbox)? {
        return Err("Trash changed · Sync again".into());
    }
    let mut next = Bin::default();
    for mut e in snap.entries {
        e.key = upgrade(&e.key);
        if !valid(&e.key)
            || e.rev.len() != 32
            || !e.rev.bytes().all(|c| c.is_ascii_hexdigit())
            || e.title.len() > 2048
            || e.expired && e.deleted == 0
        {
            return Err("Invalid Trash response".into());
        }
        if next.records.insert(e.key.clone(), e).is_some() {
            return Err("Duplicate Trash entry".into());
        }
    }
    if state.records.keys().any(|k| !next.records.contains_key(k)) {
        return Err("Trash history missing on server · Check Worker".into());
    }
    if !next.records.is_empty() {
        next.scope = scope(cfg)?
    }
    if next.records != state.records || state.pending() {
        next.save()?;
    }
    reconcile(&next, Some((&state, cache)), stamp())?;
    Ok(next)
}
