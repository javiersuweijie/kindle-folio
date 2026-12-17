// The only code that clears a library. A reset moves named Folio data into
// private staging first. Until commit, failure restores the old paths. After
// commit the only recursive deletion target is the retired staging directory.
use super::*;

const STAGE: &str = ".folio-reset-staging";
const COMMITTED: &str = ".folio-reset-committed";
const PURGE: &str = ".folio-reset-purge";
const LINK: &str = "folio-vault-generation.json";
const DIRS: &[&str] = &[
    "books",
    "notebooks",
    "notes",
    "review",
    "history",
    "trash",
    "pdf-reload",
];
const PDF_DIRS: &[&str] = &["documents", "import", "PDFs"];
const FILES: &[&str] = &[
    "last-book",
    "folio-v2-mirror.json",
    "folio-mirror.json",
    "folio-layout.json",
    "trash-v1.json",
    "worker-v2.txt",
    "folio-status.txt",
    LINK,
];
pub const INITIAL: &str = "00000000000000000000000000000000";
pub const WORKER_CLEARED: &str = "Shared vault reset · device cleared";
pub const LINKED_RESET: &str = "Shared vault reset · clearing this device";
pub const LOCAL: &str = "reset-local";
pub const SHARED: &str = "reset-shared";
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Local,
    Shared,
    Linked,
}
pub type Task = std::thread::JoinHandle<Result<Mode, String>>;

pub fn valid(gen: &str) -> bool {
    gen.len() == 32
        && gen
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn cache(s: &str) -> bool {
    s.strip_prefix("dav-")
        .and_then(|v| v.strip_suffix(".json"))
        .is_some_and(|v| v.len() == 16 && v.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn linked(cfg: &Value) -> R<Option<String>> {
    let scope = trash::scope(cfg)?;
    let path = root().join(LINK);
    if path.try_exists()? {
        let saved = jsonfile(&path)?;
        if saved["scope"] != scope {
            return Ok(None);
        }
        let id = saved["generation"]
            .as_str()
            .filter(|g| valid(g))
            .ok_or("Check Folio vault identity")?;
        return Ok(Some(id.into()));
    }
    // Recognize an existing 0.5.x link during the upgrade, even when
    // the other client has already performed the first shared reset.
    Ok(root()
        .join(format!("dav-{}.json", &scope[..16]))
        .is_file()
        .then(|| INITIAL.into()))
}
fn link(cfg: &Value, id: &str) -> R<Vec<u8>> {
    Ok(serde_json::to_vec(
        &json!({"generation":id,"scope":trash::scope(cfg)?}),
    )?)
}
// Called on the first authenticated root listing, before sending deletions
// or file data. A first-time connection joins the current generation.
pub fn changed(cfg: &Value, gen: Option<&str>) -> R<bool> {
    let old = linked(cfg)?;
    let Some(id) = gen else {
        if old.as_deref().is_some_and(|s| s != INITIAL) {
            return Err("Vault version missing · Update your Worker".into());
        }
        return Ok(false);
    };
    if !valid(id) {
        return Err("Invalid vault version".into());
    }
    if let Some(prior) = old {
        if prior != id {
            if id == INITIAL {
                return Err("Vault was replaced · Verify your Worker".into());
            }
            return Ok(true);
        }
    }
    let path = root().join(LINK);
    let data = link(cfg, id)?;
    if fs::read(&path).ok().as_deref() != Some(data.as_slice()) {
        put(&path, &data)?;
    }
    Ok(false)
}

fn directory(p: &Path) -> R<bool> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => Ok(true),
        Ok(_) => Err("Unexpected folder or symlink · reset stopped".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn lock(name: &str) -> R<fs::File> {
    let f = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root().join(name))?;
    f.try_lock()
        .map_err(|_| "Folio is busy · try again after sync")?;
    Ok(f)
}
fn pdf_paths(base: &Path, dir: &Path, files: &mut Vec<PathBuf>) -> R<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let ty = entry.file_type()?;
        if ty.is_dir() {
            pdf_paths(base, &path, files)?;
        } else if ty.is_file()
            && (path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("pdf"))
                || path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.starts_with(".pdf-") && s.ends_with(".tmp")))
        {
            files.push(path.strip_prefix(base)?.to_owned());
        }
    }
    Ok(())
}
// Never derive a deletion target from notebook metadata, a sync response,
// or a path passed to the app. Leave unrelated import and export files alone.
fn targets(base: &Path) -> R<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for name in DIRS {
        if directory(&base.join(name))? {
            paths.push(PathBuf::from(name));
        }
    }
    for name in PDF_DIRS {
        let dir = base.join(name);
        if directory(&dir)? {
            pdf_paths(base, &dir, &mut paths)?;
        }
    }
    for entry in fs::read_dir(base)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        if FILES.contains(&s) || cache(s) {
            if !entry.file_type()?.is_file() {
                return Err("Unexpected metadata file · reset stopped".into());
            }
            paths.push(name.into());
        }
    }
    Ok(paths)
}
fn move_files(from: &Path, to: &Path, files: Vec<PathBuf>, rollback: bool) -> R<()> {
    for f in files {
        let dst = to.join(&f);
        let mut parent = to.to_owned();
        for part in f.parent().unwrap().components() {
            parent.push(part);
            if !directory(&parent)? {
                fs::create_dir(&parent)?;
            }
        }
        if dst.is_symlink() {
            return Err("Symlink in reset destination".into());
        }
        if dst.try_exists()? {
            // The Kindle launcher recreates notes/ before the editor starts.
            if rollback && f == Path::new("notes") && directory(&dst)? {
                fs::remove_dir(&dst)?;
            } else {
                return Err("Reset path collision · check Folio storage".into());
            }
        }
        fs::rename(from.join(f), dst)?;
    }
    Ok(())
}
fn rollback() -> R<()> {
    let stage = root().join(STAGE);
    if directory(&stage)? {
        let data = stage.join("data");
        if directory(&data)? {
            move_files(&data, &root(), targets(&data)?, true)?;
        }
        fs::remove_dir_all(stage)?;
    }
    Ok(())
}
fn finalize() -> R<()> {
    let committed = root().join(COMMITTED);
    if directory(&committed)? {
        let books = root().join("books");
        if !directory(&books)? {
            fs::create_dir(&books)?;
        }
        put(&books.join(".initialized"), b"1")?;
        let new = committed.join("new-generation");
        if new.try_exists()? {
            if !fs::symlink_metadata(&new)?.is_file() {
                return Err("Invalid vault metadata".into());
            }
            fs::rename(new, root().join(LINK))?;
        }
        fs::rename(committed, root().join(PURGE))?;
    }
    let purge = root().join(PURGE);
    if directory(&purge)? {
        fs::remove_dir_all(purge)?;
    }
    Ok(())
}
pub fn interrupted() -> bool {
    [STAGE, COMMITTED, PURGE]
        .iter()
        .any(|s| root().join(s).try_exists().unwrap_or(true))
}
pub fn recover() -> R<()> {
    if interrupted() {
        let _worker = lock(".folio-worker.lock")?;
        let _edit = lock(".folio-edit.lock")?;
        let _books = lock(".folio-books.lock")?;
        rollback()?;
        finalize()?;
    }
    Ok(())
}
// Caller holds the worker lock. Never contact R2 for a local reset.
pub fn apply(mode: Mode, expected: &str) -> R<()> {
    let _edit = lock(".folio-edit.lock")?;
    let _books = lock(".folio-books.lock")?;
    let base = root();
    if !directory(&base)?
        || base.canonicalize()?.parent().is_none()
        || !base.join("books/.initialized").is_file()
        || interrupted()
    {
        return Err("Check Folio storage before resetting".into());
    }
    let mut files = targets(&base)?;
    let config = base.join("folio.json");
    if config.is_symlink() {
        return Err("Check folio.json before resetting".into());
    }
    let mut cfg = jsonfile(&config)?;
    let stage = base.join(STAGE);
    let data = stage.join("data");
    fs::create_dir(&stage)?;
    let result = (|| -> R<()> {
        fs::create_dir(&data)?;
        if mode == Mode::Local {
            if cfg["webdav"].is_object() {
                cfg["webdav"]["enabled"] = json!(false);
                put(&config, &serde_json::to_vec_pretty(&cfg)?)?;
            }
        } else {
            let dav = &cfg["webdav"];
            if expected != trash::scope(dav)? {
                return Err("Sync account changed · check the server".into());
            }
            let prior = linked(dav)?;
            let next = match mode {
                Mode::Shared => dav::reset_shared(dav, prior.as_deref().unwrap_or(INITIAL))?,
                Mode::Linked => {
                    let prior = prior.ok_or("No existing vault link")?;
                    let id = dav::reset_version(dav)?;
                    if dav["enabled"] != true || id == INITIAL || id == prior {
                        return Err("Vault reset could not be verified".into());
                    }
                    id
                }
                _ => unreachable!(),
            };
            // A first connection can create a link during reset_shared.
            if base.join(LINK).try_exists()? && !files.iter().any(|f| f == Path::new(LINK)) {
                files.push(PathBuf::from(LINK));
            }
            put(&stage.join("new-generation"), &link(dav, &next)?)?;
        }
        move_files(&base, &data, files, false)?;
        fs::rename(&stage, base.join(COMMITTED))?;
        Ok(())
    })();
    if let Err(e) = result {
        rollback()?;
        return Err(e);
    }
    finalize()?;
    for dir in ["documents", "notes", "import", "PDFs"] {
        fs::create_dir_all(base.join(dir))?;
    }
    Ok(())
}

impl App {
    pub fn reset_form(&self) -> bool {
        self.menu == "edit" && matches!(self.entry.mode.as_str(), LOCAL | SHARED)
    }
    pub fn reset_ready(&self) -> bool {
        self.reset_form()
            && self
                .entry
                .text
                .eq_ignore_ascii_case(if self.entry.mode == SHARED {
                    "erase all"
                } else {
                    "clear"
                })
    }
    pub fn reset_prompt(&mut self, shared: bool) -> R<()> {
        if self.menu != "services" || self.job.is_some() || self.reset_job.is_some() {
            return Err("Wait for the current job to finish".into());
        }
        if shared {
            let cfg = jsonfile(&root().join("folio.json"))?;
            let dav = &cfg["webdav"];
            if !dav.is_object() {
                return Err("Set up WebDAV & Cloudflare R2 first".into());
            }
            let url = endpoint(&dav["url"])?;
            let user = required(dav, "username")?;
            required(dav, "password")?;
            let scope = trash::scope(dav)?;
            self.edit(SHARED, &format!("{user}  ·  {url}"), "");
            self.entry.original = scope;
        } else {
            self.edit(LOCAL, "", "");
        }
        Ok(())
    }
    pub fn begin_reset(&mut self, mode: Mode) -> R<()> {
        if self.job.is_some() || self.reset_job.is_some() {
            return Err("Wait for sync to finish".into());
        }
        if mode != Mode::Linked
            && (!self.reset_ready() || (mode == Mode::Shared) != (self.entry.mode == SHARED))
        {
            return Err("Type the confirmation first".into());
        }
        self.flush_ink()?;
        let scope = if mode == Mode::Linked {
            trash::scope(&jsonfile(&root().join("folio.json"))?["webdav"])?
        } else {
            self.entry.original.clone()
        };
        let task = std::thread::Builder::new()
            .name("folio-reset".into())
            .spawn(move || {
                let result = (|| -> R<()> {
                    let _worker = lock(".folio-worker.lock")?;
                    apply(mode, &scope)
                })();
                result.map(|()| mode).map_err(|err| err.to_string())
            })?;
        self.reset_job = Some(task);
        self.entry = Entry::default();
        self.show("erasing");
        Ok(())
    }
    pub fn poll_reset(&mut self, wait: bool) {
        if self
            .reset_job
            .as_ref()
            .is_none_or(|j| !wait && !j.is_finished())
        {
            return;
        }
        let result = self
            .reset_job
            .take()
            .unwrap()
            .join()
            .unwrap_or_else(|_| Err("Reset interrupted".into()));
        if let Err(error) = result {
            eprintln!("Folio reset: {error}");
            if interrupted() {
                // Never mirror an in-memory snapshot into a partially reset vault.
                self.changed = None;
                self.quit = true;
                return;
            }
            self.sync =
                jsonfile(&root().join("folio.json")).is_ok_and(|v| v["webdav"]["enabled"] == true);
            self.show("services");
            self.status = error;
            self.say(&self.status.clone());
            return;
        }
        // Release the old PDF and undo stacks before allocating a fresh board.
        self.pdf_cache.clear();
        self.pdf = None;
        self.books = vec![selection::blank()];
        self.undo.clear();
        self.redo.clear();
        self.idx = 0;
        self.changed = None;
        match App::new() {
            Ok(mut fresh) => {
                fresh.status = match result.unwrap() {
                    Mode::Local => "Device cleared · sync paused",
                    Mode::Shared => "Shared vault and this device cleared",
                    Mode::Linked => "Shared reset applied · device cleared",
                }
                .into();
                if fresh.sync {
                    fresh.due = Instant::now() + Duration::from_secs(3);
                }
                fresh.say(&fresh.status.clone());
                *self = fresh;
            }
            Err(e) => {
                eprintln!("Restart Folio after reset: {e}");
                self.quit = true;
            }
        }
    }

    pub fn reset_header(&mut self) {
        let shared = self.entry.mode == SHARED;
        let ready = self.reset_ready();
        let g = &mut self.board;
        g.button("arrow-left", 38., 37., 24., BLACK, "close");
        g.text("Sync & services", 75., 43., 18., BOLD, BLACK);
        g.fill(a(0., 74., 744., 1.), 160);
        g.icon(
            if shared { "cloud" } else { "trash-2" },
            66.,
            126.,
            29.,
            BLACK,
        );
        g.text(
            if shared {
                "Erase the shared vault?"
            } else {
                "Clear this device?"
            },
            96.,
            136.,
            28.,
            BOLD,
            BLACK,
        );
        let info = if shared {
            g.fit(&self.entry.title, 650., 17., BOLD)
        } else {
            "Only this Folio library will be erased.".into()
        };
        g.text(&info, 51., 180., 17., BOLD, BLACK);
        let lines = if shared {
            [
                "This clears R2 and this device. Linked devices erase their",
                "libraries automatically on next sync, even private notebooks",
                "and unsynced work. All vault files, PDFs, Trash and history",
                "are included. Close Obsidian on linked devices first.",
            ]
        } else {
            [
                "All notebooks, imported and exported PDFs, Trash, history",
                "and every file in this vault will be removed, including",
                "unsynced edits. R2 and other devices keep their copies.",
                "Sync pauses. Reconnecting can bring old notes back.",
            ]
        };
        for (i, line) in lines.iter().enumerate() {
            g.text(line, 51., 221. + i as f32 * 28., 18., FONT, 48);
        }
        g.text(
            "Permanent deletion. No 30-day recovery.",
            51.,
            353.,
            18.,
            BOLD,
            BLACK,
        );
        g.text(
            if shared {
                "Type  erase all  to confirm"
            } else {
                "Type  clear  to confirm"
            },
            51.,
            407.,
            18.,
            BOLD,
            BLACK,
        );
        g.round(a(51., 424., 642., 56.), 10., BLACK, 1.2);
        let left = &self.entry.text[..self.entry.cursor];
        let right = &self.entry.text[self.entry.cursor..];
        let text = g.fit(&format!("{left}|{right}"), 605., 20., FONT);
        g.text(&text, 67., 459., 20., FONT, BLACK);
        let cancel = a(51., 504., 245., 57.);
        g.round(cancel, 11., BLACK, 1.);
        g.center("Cancel", 173., 540., 18., BOLD, BLACK);
        g.hit(cancel, "close");
        let erase = a(314., 504., 379., 57.);
        g.round(erase, 11., if ready { BLACK } else { 225 }, 0.);
        g.center(
            if shared {
                "Erase everywhere"
            } else {
                "Clear this device"
            },
            503.,
            540.,
            18.,
            BOLD,
            if ready { 255 } else { 112 },
        );
        g.hit(erase, if ready { "eraseConfirmed" } else { "noop" });
    }
}
