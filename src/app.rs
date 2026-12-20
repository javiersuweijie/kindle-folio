use super::*;
pub const SHAPES: [&str; 4] = ["box", "circle", "arrow", "line"];
pub const PAPERS: [&str; 4] = ["dots", "lines", "grid", "blank"];
#[derive(Default)]
pub struct Entry {
    pub mode: String,
    pub title: String,
    pub text: String,
    pub cursor: usize,
    pub shift: bool,
    pub original: String,
    pub frame: Option<bool>,
    pub lines: Vec<typing::Line>,
    pub mark: Option<usize>,
    pub box_width: Option<f32>,
}
impl Entry {
    pub fn insert(&mut self, text: &str) {
        let r = self.selection();
        self.cursor = r.start + text.len();
        self.text.replace_range(r, text);
        self.mark = None;
        self.shift = false;
    }
    pub fn left(&self) -> usize {
        if self.text[..self.cursor].ends_with("\r\n") {
            return self.cursor - 2;
        }
        self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map(|p| p.0)
            .unwrap_or(0)
    }
    pub fn right(&self) -> usize {
        if self.text[self.cursor..].starts_with("\r\n") {
            return self.cursor + 2;
        }
        self.text[self.cursor..]
            .chars()
            .next()
            .map(|c| c.len_utf8() + self.cursor)
            .unwrap_or(self.cursor)
    }
}
// A new stroke needs just a length for undo. An inverse operation owns
// only the removed tail. Keep snapshots for edits to existing objects.
pub enum History {
    Cut(usize),
    Extend(Vec<Item>),
    Replace(Vec<Item>),
    Layer(usize, Option<Layer>),
    Rename(String),
}
impl History {
    fn apply(self, page: &mut Page) -> Self {
        let layer = page.layer_mut(page.active);
        let items = &mut layer.items;
        match self {
            Self::Cut(n) => Self::Extend(items.split_off(n.min(items.len()))),
            Self::Extend(mut v) => {
                let n = items.len();
                items.append(&mut v);
                Self::Cut(n)
            }
            Self::Replace(v) => Self::Replace(std::mem::replace(items, v)),
            Self::Rename(s) => Self::Rename(std::mem::replace(&mut layer.name, s)),
            Self::Layer(i, Some(l)) => {
                page.insert_layer(i, l);
                Self::Layer(i, None)
            }
            Self::Layer(i, None) => Self::Layer(i, Some(page.remove_layer(i))),
        }
    }
}
pub(crate) struct Drag {
    pub(crate) cmd: Option<String>,
    pub(crate) since: Instant,
    pub(crate) cancelled: bool,
    tool: usize,
    start: (f32, f32),
    prev: (f32, f32),
    moved: bool,
    ink: Item,
    fragments: Vec<Item>,
    sample: Pt,
    dynamics: brush::Dynamics,
    view: View,
    sel: Option<usize>,
    finger: bool,
    threshold: f32,
    caret: Option<usize>,
}
pub struct App {
    pub board: Board,
    #[cfg(feature = "kindle")]
    pub(crate) pan: Option<pan::Preview>,
    pub books: Vec<Book>,
    pub idx: usize,
    pub pdf_cache: pdf::PageCache,
    pub pdf: Option<pdf::Paper>,
    pub view: View,
    pub tool: usize,
    pub brush: Brush,
    pub shape: usize,
    pub color: u8,
    pub size: f32,
    pub focus: bool,
    pub sel: Option<usize>,
    pub undo: Vec<(usize, History)>,
    pub redo: Vec<(usize, History)>,
    pub rail: layers::Rail,
    pub clipboard: Option<lasso::Clipboard>,
    pub paste_target: Option<(f32, f32)>,
    pub back: Vec<(usize, usize, View)>,
    pub menu: String,
    pub offset: usize,
    pub entry: Entry,
    pub vault: vault::Vault,
    pub anchor: (f32, f32),
    pub query: String,
    pub pick_id: usize,
    pub url: String,
    pub msg: String,
    pub until: Instant,
    pub files: Vec<String>,
    pub quit: bool,
    pub dirty: bool,
    pub(crate) drag: Option<Drag>,
    pub silent: bool,
    pub reset_job: Option<reset::Task>,
    pub job: Option<Child>,
    pub due: Instant,
    pub(crate) open_sync_retry: Option<usize>,
    pub changed: Option<Instant>,
    ink_job: Option<std::thread::JoinHandle<bool>>,
    ink_pending: bool,
    retry_write: Option<Instant>,
    pub last_ink: Option<Instant>,
    pub status: String,
    pub sync: bool,
    pub pdf_sync: bool,
    pub layout: layout::Layout,
    pub updates: updates::Screen,
    pub connection: connection::Connection,
    pub probing: bool,
    pub library: selection::Library,
    pub lasso: lasso::Lasso,
}
impl App {
    pub fn b(&self) -> &Book {
        &self.books[self.idx]
    }
    pub fn bm(&mut self) -> &mut Book {
        &mut self.books[self.idx]
    }
    pub fn new() -> R<Self> {
        reset::recover()?;
        for dir in ["books", "documents", "notes", "import", "PDFs"] {
            fs::create_dir_all(root().join(dir))?;
        }
        let bin = trash::maintain()?;
        let mut books = vec![];
        for e in fs::read_dir(root().join("books"))?.flatten() {
            if e.path().extension().is_some_and(|x| x == "json") {
                match Book::load(&e.path()) {
                    Ok(b) => {
                        let _ = fs::remove_file(root().join("pdf-reload").join(&b.id));
                        books.push(b)
                    }
                    Err(e) => eprintln!("Skipping unreadable book: {e}"),
                }
            }
        }
        if books.is_empty()
            && !root().join("books/loop.json").exists()
            && !root().join("books/.initialized").exists()
            && bin.records.is_empty()
        {
            books = seed()?
        }
        books.sort_by_key(|b| std::cmp::Reverse(b.updated));
        if books.is_empty() {
            books.push(selection::blank());
        }
        if !root().join("books/.initialized").exists() {
            put(&root().join("books/.initialized"), b"1")?;
        }
        let recovering = std::env::var_os("FOLIO_RECOVER").is_some();
        let last = if recovering {
            "loop".to_owned()
        } else {
            fs::read_to_string(root().join("last-book")).unwrap_or_else(|_| "loop".into())
        };
        let idx = books.iter().position(|b| b.id == last).unwrap_or(0);
        let cfg = jsonfile(&root().join("folio.json")).unwrap_or_default();
        let prefs = jsonfile(&root().join("pen.json")).unwrap_or_default();
        let mut app = Self {
            board: Board::new(),
            #[cfg(feature = "kindle")]
            pan: None,
            books,
            idx,
            pdf_cache: pdf::PageCache::default(),
            pdf: None,
            view: View::default(),
            tool: 2,
            brush: serde_json::from_value(prefs["brush"].clone()).unwrap_or_default(),
            shape: 0,
            color: 20,
            size: prefs["width"]
                .as_f64()
                .map(|v| v as f32)
                .filter(|v| WEIGHTS.contains(v))
                .unwrap_or(2.4),
            focus: false,
            sel: None,
            undo: vec![],
            redo: vec![],
            back: vec![],
            menu: String::new(),
            offset: 0,
            entry: Entry::default(),
            vault: Default::default(),
            anchor: (62., 151.),
            query: String::new(),
            pick_id: 0,
            url: String::new(),
            msg: String::new(),
            until: Instant::now(),
            files: vec![],
            quit: false,
            dirty: true,
            drag: None,
            silent: false,
            reset_job: None,
            job: None,
            open_sync_retry: None,
            due: Instant::now() + Duration::from_secs(if bin.pending() { 3 } else { 300 }),
            changed: None,
            ink_job: None,
            ink_pending: false,
            retry_write: None,
            last_ink: None,
            status: String::new(),
            updates: Default::default(),
            connection: Default::default(),
            probing: false,
            library: selection::Library::new(bin),
            lasso: Default::default(),
            rail: Default::default(),
            clipboard: None,
            paste_target: None,
            sync: cfg["webdav"]["enabled"] == true,
            pdf_sync: cfg["sync_pdfs"] == true,
            layout: layout::Layout::load()?,
        };
        app.rail.reveal(app.books[app.idx].page());
        if updates::safe_mode() {
            app.say("Safe mode · automatic sync and updates paused");
        } else if recovering {
            app.say("Recovered after an interrupted session");
        }
        if let Err(e) = app.load_pdf() {
            app.say(&e.to_string());
        }
        Ok(app)
    }
    pub fn say(&mut self, s: &str) {
        self.msg = s.into();
        self.until = Instant::now() + Duration::from_secs(4);
        self.dirty = true
    }
    pub fn show(&mut self, menu: &str) {
        self.library.clear();
        self.entry.frame = None;
        self.menu = menu.to_string();
        self.offset = 0;
        self.msg.clear();
        self.dirty = true;
        if menu == "vault" {
            if let Err(e) = self.vault_list() {
                self.say(&e.to_string())
            }
        }
        if matches!(menu, "files" | "review") {
            self.files.clear();
            if let Ok(map) = layout::Layout::load() {
                self.layout = map;
            }
            for dir in match menu {
                "review" => vec!["review"],
                _ => vec!["import", "PDFs", "notes"],
            } {
                let base = root().join(dir);
                let mut files = vec![];
                walk(&base, &base, &mut files, 0);
                for file in files {
                    let lower = file.to_lowercase();
                    if dir == "notes" && self.layout.known(&file) && !lower.ends_with(".md") {
                        continue;
                    }
                    if menu == "files" && lower.ends_with(".pdf") {
                        self.files.push(format!("{dir}/{file}"))
                    }
                    if menu == "review" {
                        self.files.push(file);
                    }
                }
            }
            self.files.sort();
        }
    }
    pub fn edit(&mut self, mode: &str, title: &str, text: &str) {
        self.entry = Entry {
            mode: mode.into(),
            title: title.into(),
            text: text.into(),
            cursor: text.len(),
            ..Default::default()
        };
        self.show("edit")
    }
    pub(crate) fn load_pdf(&mut self) -> R<()> {
        self.pdf_cache.show(&self.books[self.idx], &mut self.pdf)
    }
    pub(crate) fn warm_pdf(&mut self) {
        if self.menu.is_empty()
            && !self.writing()
            && self.job.is_none()
            && self
                .last_ink
                .is_none_or(|t| t.elapsed() > Duration::from_millis(350))
        {
            self.pdf_cache.idle();
        }
    }
    // At most one snapshot is being written. New strokes arriving during
    // that write collapse into a single newer snapshot, never a queue of books.
    // Only the input thread changes the live Book. Background errors are
    // retried synchronously with the newest version before changing context.
    fn submit_ink(&mut self) -> R<()> {
        self.bm().demo = false;
        self.bm().updated = stamp();
        self.changed = Some(Instant::now());
        self.last_ink = self.changed;
        self.ink_pending = true;
        self.poll_ink()
    }
    pub fn poll_ink(&mut self) -> R<()> {
        if self.retry_write.is_some_and(|t| Instant::now() < t) {
            return Ok(());
        }
        if self.ink_job.as_ref().is_some_and(|job| !job.is_finished()) {
            return Ok(());
        }
        if self
            .ink_job
            .take()
            .is_some_and(|job| !job.join().unwrap_or(false))
        {
            self.ink_pending = true;
            return self.flush_ink();
        }
        if !self.ink_pending {
            return Ok(());
        }
        if self.job.is_some() {
            return self.flush_ink();
        }
        let snapshot = self.b().clone();
        match std::thread::Builder::new()
            .name("folio-save".into())
            .spawn(move || snapshot.save().is_ok())
        {
            Ok(job) => {
                self.ink_pending = false;
                self.ink_job = Some(job);
            }
            Err(_) => self.flush_ink()?,
        }
        Ok(())
    }
    pub fn flush_ink(&mut self) -> R<()> {
        if self
            .ink_job
            .take()
            .is_some_and(|job| !job.join().unwrap_or(false))
        {
            self.ink_pending = true;
        }
        if self.ink_pending {
            if let Err(e) = self.store_current() {
                self.retry_write = Some(Instant::now() + Duration::from_secs(3));
                return Err(e);
            }
            self.retry_write = None;
            self.ink_pending = false;
        }
        Ok(())
    }
    pub(crate) fn save(&mut self) -> R<()> {
        self.bm().demo = false;
        self.bm().updated = stamp();
        // The latest edit already contains all strokes, even if there is a
        // previous snapshot finishing. It must win the final rename.
        if let Some(job) = self.ink_job.take() {
            let _ = job.join();
        }
        self.ink_pending = true;
        self.flush_ink()?;
        self.dirty = true;
        self.changed = Some(Instant::now());
        Ok(())
    }
    fn store_current(&mut self) -> R<()> {
        if let Err(err) = self.b().save() {
            // The sync child can move a remote deletion while the pen is down.
            // Keep that final input in an independent notebook before reloading.
            if !trash::blocked(&trash::book_key(&self.b().id))? {
                return Err(err);
            }
            let mut copy = self.b().clone();
            copy.id = unique();
            copy.title = format!("Recovered · {}", copy.title);
            copy.save()?;
            *self.bm() = copy;
            self.back.clear();
            put(&root().join("last-book"), self.b().id.as_bytes())?;
            self.say("Original in Trash · Saved a recovered notebook");
        }
        Ok(())
    }
    pub(crate) fn checkpoint(&mut self) {
        self.remember(History::Replace(self.b().items().to_vec()))
    }
    pub(crate) fn remember(&mut self, old: History) {
        if self.undo.len() >= 40 {
            self.undo.remove(0);
        }
        self.undo.push((self.b().page().active, old));
        self.redo.clear()
    }
    fn append(&mut self, mut o: Item) -> R<()> {
        if !self.b().writable() {
            return Err("Show this layer before editing".into());
        }
        if !self.b().is_pdf() && o.points.is_empty() {
            if o.rect.h > SHEET.h || o.rect.w > SHEET.w {
                return Err("Too large for one page · shorten or split the text".into());
            }
            o.shift(
                o.rect.x.clamp(0., SHEET.w - o.rect.w) - o.rect.x,
                o.rect.y.clamp(0., SHEET.h - o.rect.h) - o.rect.y,
            );
        }
        self.checkpoint();
        self.bm().items_mut().push(o);
        self.save()
    }
    pub fn go(&mut self, id: usize, pos: usize, remember: bool) -> R<()> {
        self.flush_ink()?;
        if id >= self.books.len() || pos >= self.books[id].pages.len() {
            return Err("Page unavailable".into());
        }
        if remember && (id != self.idx || pos != self.b().pos) {
            self.back.push((self.idx, self.b().pos, self.view));
            if self.back.len() > 128 {
                self.back.remove(0);
            }
        }
        self.clear_picks();
        self.rail = Default::default();
        let changed_book = self.idx != id;
        self.idx = id;
        self.bm().pos = pos;
        self.rail.reveal(self.books[self.idx].page());
        self.sel = None;
        self.show("");
        self.undo.clear();
        self.redo.clear();
        self.view = View::default();
        self.b().save()?;
        if changed_book {
            put(&root().join("last-book"), self.b().id.as_bytes())?;
        }
        self.load_pdf()
    }
    pub(crate) fn add_book(&mut self, b: Book) -> R<()> {
        b.save()?;
        self.books.push(b);
        self.tool = 2;
        self.changed = Some(Instant::now());
        self.go(self.books.len() - 1, 0, true)
    }
    pub fn import(&mut self, path: &Path) -> R<()> {
        #[cfg(feature = "kindle")]
        {
            let len = fs::metadata(path)?.len();
            if len > 64 * 1024 * 1024 {
                return Err("Scribe preview · Use a PDF under 64 MiB".into());
            }
            reserve_storage(len)?;
        }
        let data = fs::read(path)?;
        let id = format!("{}.pdf", &hash(&data)[..24]);
        if let Some(i) = self.books.iter().position(|b| b.pdf == id) {
            return self.go(i, self.books[i].pos, true);
        }
        let file = root().join("documents").join(&id);
        put(&file, &data)?;
        drop(data);
        let doc = pdf::Document::open(&file)?;
        let mut b = Book::new(
            "PDFs",
            &path.file_stem().unwrap_or_default().to_string_lossy(),
        );
        b.pdf = id;
        b.pages = (0..doc.doc.pages().len())
            .map(|i| Page {
                pdf: Some(i),
                ..Page::default()
            })
            .collect();
        self.pdf_cache.open(&b.pdf, doc);
        self.add_book(b)
    }
    pub fn links(&self) -> Vec<usize> {
        self.books
            .iter()
            .enumerate()
            .filter_map(|(i, b)| {
                let linked = |s: &Book, d: &Book| {
                    s.links.contains(&d.id)
                        || s.pages.iter().any(|p| {
                            p.visible().any(|o| {
                                o.kind == "link"
                                    && o.text.split(['@', '|']).next() == Some(d.id.as_str())
                            })
                        })
                };
                (i != self.idx && (linked(self.b(), b) || linked(b, self.b()))).then_some(i)
            })
            .collect()
    }
    pub fn targets(&self) -> Vec<usize> {
        let mut list = vec![];
        if let Some(pdf) = &self.pdf {
            for (_, dest) in &pdf.links {
                if !list.contains(dest) {
                    list.push(*dest)
                }
            }
        }
        list
    }
    fn follow(&mut self, x: f32, y: f32) -> R<bool> {
        if !self.b().writable() {
            return Ok(false);
        }
        let hit = self
            .b()
            .items()
            .iter()
            .enumerate()
            .rev()
            .find(|(_, o)| matches!(o.kind.as_str(), "task" | "link") && o.rect.has(x, y));
        if let Some((i, o)) = hit {
            if o.kind == "task" {
                self.checkpoint();
                let o = &mut self.bm().items_mut()[i];
                o.done = !o.done;
                self.save()?;
            } else if let Some(id) = self
                .books
                .iter()
                .position(|b| o.text.split(['@', '|']).next() == Some(&b.id))
            {
                let page = o
                    .text
                    .split('|')
                    .next()
                    .and_then(|s| s.split_once('@'))
                    .and_then(|(_, p)| p.parse().ok())
                    .unwrap_or(self.books[id].pos);
                self.go(id, page, true)?;
            } else {
                return Err("Linked notebook unavailable".into());
            }
            return Ok(true);
        }
        if let Some(p) = &self.pdf {
            let mut hits: Vec<_> = p
                .links
                .iter()
                .filter(|(r, _)| r.grow(4. / self.view.z).has(x, y))
                .collect();
            hits.sort_by(|(r, _), (s, _)| {
                let score = |r: Area| (!r.has(x, y), (r.w * r.h) as u32);
                score(*r).cmp(&score(*s))
            });
            if let Some(&(_, dest)) = hits.first().copied() {
                self.go(self.idx, dest, true)?;
                return Ok(true);
            }
            if let Some((_, url)) = p
                .web
                .iter()
                .find(|(r, _)| r.grow(3. / self.view.z).has(x, y))
            {
                self.url = url.clone();
                self.show("web");
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn hold_page(&mut self, d: &Drag) -> bool {
        if d.cmd.is_some()
            || d.moved
            || !d.finger
            || d.since.elapsed() < selection::HOLD
            || self.clipboard.is_none()
        {
            return false;
        }
        let (x, y) = d.start;
        let (u, v) = d.view.from(x, y);
        self.clear_picks();
        if !self.b().writable() {
            self.say("Show this layer before pasting")
        } else if self.b().is_pdf() || SHEET.has(u, v) {
            self.msg.clear();
            self.paste_target = Some((x, y));
            self.dirty = true
        } else {
            self.say("Hold inside the page to paste")
        }
        true
    }
    pub fn hold_contact(&mut self) {
        if let Some(d) = self.drag.take() {
            if !self.hold_page(&d) {
                self.drag = Some(d);
                self.held_row()
            }
        }
    }
    fn down(&mut self, [x, y, p]: Pt, time: Option<u32>, finger: bool, rubber: bool) {
        let cmd = self
            .board
            .hits
            .iter()
            .rev()
            .find(|(r, _)| r.has(x, y))
            .map(|p| p.1.clone());
        let (u, w) = self.view.from(x, y);
        if cmd.is_none() && self.paste_target.take().is_some() {
            self.dirty = true;
            self.drag = None;
            return;
        }
        let tool = if cmd.is_none() && !rubber && self.lasso.contains(self.view, x, y) {
            lasso::MOVE
        } else if rubber {
            4
        } else if finger && self.tool != lasso::TOOL {
            1
        } else {
            self.tool
        };
        if cmd.is_none() && !self.b().writable() && tool != 1 {
            self.say("Layer hidden · Tap the eye to show it");
            self.drag = None;
            return;
        }
        if cmd.is_none() && tool != lasso::MOVE && self.lasso.bounds().is_some() {
            self.lasso.clear();
            self.dirty = true;
        }
        if cmd.is_none()
            && !self.b().is_pdf()
            && !matches!(tool, 1 | lasso::TOOL)
            && !SHEET.has(u, w)
        {
            self.drag = None;
            return;
        }
        let mut ink = Item::at(
            if tool == 3 { "marker" } else { "pen" },
            a(u, w, 0., 0.),
            "",
            if tool == 3 { 17. } else { self.size },
        );
        ink.gray = if tool == 3 { 193 } else { self.color };
        if tool == 2 {
            ink.brush = self.brush;
        }
        ink.add([u, w, p]);
        // A keyboard contact should never hit-test thousands of pen points.
        let sel = if cmd.is_none() && tool == 0 {
            self.b()
                .items()
                .iter()
                .rposition(|o| o.hit(u, w, 4. / self.view.z))
        } else {
            None
        };
        let linked = cmd.is_none()
            && !finger
            && (self.pdf.as_ref().is_some_and(|p| {
                p.links
                    .iter()
                    .any(|(r, _)| r.grow(4. / self.view.z).has(u, w))
                    || p.web
                        .iter()
                        .any(|(r, _)| r.grow(4. / self.view.z).has(u, w))
            }) || self
                .b()
                .items()
                .iter()
                .any(|o| matches!(o.kind.as_str(), "link" | "task") && o.rect.has(u, w)));
        let threshold = if finger {
            7.
        } else if linked {
            4.
        } else {
            0.65
        };
        let caret =
            (cmd.as_deref() == Some("caret")).then(|| self.entry.index_at(&self.board, x, y));
        self.drag = Some(Drag {
            caret,
            since: Instant::now(),
            cancelled: false,
            threshold,
            cmd,
            tool,
            start: (x, y),
            prev: (x, y),
            moved: false,
            ink,
            fragments: vec![],
            sample: [u, w, p],
            dynamics: brush::Dynamics::new(time),
            view: self.view,
            sel,
            finger,
        });
    }
    fn erase(&mut self, p: (f32, f32), q: (f32, f32)) {
        let (x, y) = self.view.from(p.0, p.1);
        let (u, v) = self.view.from(q.0, q.1);
        let ([x, y, _], [u, v, _]) = if self.b().is_pdf() {
            ([x, y, 0.], [u, v, 0.])
        } else {
            let Some(pair) = SHEET.clip([x, y, 0.], [u, v, 0.]) else {
                return;
            };
            pair
        };
        let radius = 9. / self.view.z;
        let steps = (((x - u).hypot(y - v) / radius).ceil() as usize).clamp(1, 256);
        let contact = Area::between(x, y, u, v).grow(radius + 13.);
        self.bm().items_mut().retain(|o| {
            if !o.rect.intersects(contact) {
                return true;
            }
            !(0..=steps).any(|i| {
                let t = i as f32 / steps as f32;
                o.hit(x + t * (u - x), y + t * (v - y), radius)
            })
        });
    }
    #[cfg(feature = "kindle")]
    pub fn cancel_touch(&mut self) {
        if self.drag.as_ref().is_some_and(|d| d.finger) {
            self.drag = None;
            self.dirty = true;
        }
    }
    pub fn contact(
        &mut self,
        phase: &str,
        [x, y, pressure]: Pt,
        time: Option<u32>,
        finger: bool,
        rubber: bool,
    ) -> R<()> {
        if self.reset_job.is_some() {
            return Ok(());
        }
        if phase == "down" {
            self.down([x, y, pressure], time, finger, rubber);
            // The preview uses pix as scratch. Palm rejection can transfer
            // touch directly to the pen, without a preceding finger-up.
            #[cfg(feature = "kindle")]
            if self.pan.is_some()
                && self
                    .drag
                    .as_ref()
                    .is_some_and(|d| d.cmd.is_none() && d.tool != 1)
            {
                self.repaint();
            }
            return Ok(());
        }
        if !matches!(phase, "move" | "up") {
            return Ok(());
        }
        let Some(mut d) = self.drag.take() else {
            return Ok(());
        };
        let up = phase == "up";
        let dx = x - d.start.0;
        let dy = y - d.start.1;
        let (u, w) = self.view.from(x, y);
        if let Some(cmd) = &d.cmd {
            if let Some(start) = d.caret {
                if self.menu != "edit" || self.reset_form() {
                    return Ok(());
                }
                d.moved |= dx.hypot(dy) >= 3.5;
                if up || d.moved {
                    let e = &mut self.entry;
                    let end = if d.moved {
                        e.index_at(&self.board, x, y)
                    } else {
                        start
                    };
                    let mark = (start != end).then_some(start);
                    if e.cursor != end || e.mark != mark {
                        e.cursor = end;
                        e.mark = mark;
                        self.dirty = true;
                    }
                }
                if !up {
                    self.drag = Some(d);
                }
                return Ok(());
            }
            if dx.hypot(dy) > 12. {
                d.cancelled = true;
            }
            if !d.cancelled && d.since.elapsed() >= selection::HOLD && self.select_row(cmd, true) {
                if !up {
                    d.cmd = Some("noop".into());
                    self.drag = Some(d)
                }
                return Ok(());
            }
            if !up {
                self.drag = Some(d)
            } else if cmd.starts_with("layer:") && dy.abs() > 48. {
                self.action(if dy < 0. { "layersDown" } else { "layersUp" })?
            } else if self.menu == "reader" && dx.abs() > 65. && dx.abs() > dy.abs() {
                self.action(if dx < 0. { "moreRows" } else { "lessRows" })?
            } else if dy.abs() > 65. && !self.menu.is_empty() {
                self.action(if dy < 0. { "moreRows" } else { "lessRows" })?
            } else if !d.cancelled
                && dx.hypot(dy) < 18.
                && (!cmd.starts_with("mdAt:") || d.since.elapsed() >= selection::HOLD)
            {
                self.action(cmd)?
            }
            return Ok(());
        }
        // Text has its own placement gesture. Even a tiny pen movement
        // used to route a tap to the drag path, which had no text handler.
        // Let a finger tap place text, but keep finger swipes for navigation.
        let moved = dx.hypot(dy) > d.threshold;
        if !d.moved && !moved && self.hold_page(&d) {
            return Ok(());
        }
        if !self.b().writable() && d.tool == 1 && self.tool == 5 && !moved && !d.moved && up {
            self.say("Show this layer before editing");
            return Ok(());
        }
        if d.tool == 5 || (self.tool == 5 && d.tool == 1 && d.finger && !d.moved && !moved) {
            if !up {
                self.drag = Some(d);
                return Ok(());
            }
            let (sx, sy) = d.view.from(d.start.0, d.start.1);
            if !self.b().is_pdf() && !SHEET.has(sx, sy) {
                return Ok(());
            }
            self.place_text((sx, sy), (u, w), dx.abs() >= 16.);
            return Ok(());
        }
        if !d.moved && !moved {
            if !up {
                self.drag = Some(d);
                return Ok(());
            }
            if matches!(d.tool, lasso::TOOL | lasso::MOVE) {
                self.msg.clear();
                self.dirty = true;
                return Ok(());
            }
            if d.tool != 4 && d.tool != 0 && self.follow(u, w)? {
                return Ok(());
            }
            match d.tool {
                0 => {
                    self.sel = d.sel;
                    self.dirty = true
                }
                1 => {}
                2 | 3 => {
                    let pt = d.ink.points[0];
                    self.live_ink(&d.ink, pt, pt);
                    self.finish_ink(d)?;
                }
                4 => {
                    self.checkpoint();
                    self.erase((x, y), (x, y));
                    self.save()?;
                }
                6 => self.show("shapes"),
                _ => {
                    self.anchor = (u, w);
                    self.show("pick");
                }
            }
            return Ok(());
        }
        let first = !d.moved;
        d.moved = true;
        match d.tool {
            0 => {
                if let Some(i) = d.sel {
                    if first {
                        self.checkpoint();
                        self.sel = Some(i)
                    }
                    let z = self.view.z;
                    let (mut tx, mut ty) = ((x - d.prev.0) / z, (y - d.prev.1) / z);
                    if !self.b().is_pdf() {
                        (tx, ty) = self.b().items()[i].rect.limit_shift(tx, ty)
                    }
                    self.bm().items_mut()[i].shift(tx, ty);
                    if up {
                        self.save()?
                    }
                    self.dirty = true
                }
            }
            1 => {
                // Ignore intermediate samples at fit. A horizontal swipe can
                // still turn the page once, when the finger lifts.
                if d.view.z > 1. {
                    let old = (self.view.dx, self.view.dy);
                    self.view.dx = d.view.dx + dx;
                    self.view.dy = d.view.dy + dy;
                    if !self.b().is_pdf() {
                        self.view.bound();
                    }
                    self.dirty |= old != (self.view.dx, self.view.dy);
                    #[cfg(feature = "kindle")]
                    if up && self.pan.is_some() {
                        self.dirty = true;
                    }
                }
                if up
                    && d.finger
                    && dx.abs() > 100.
                    && dx.abs() > dy.abs() * 2.
                    && d.view.z == 1.
                    && self.b().pages.len() > 1
                {
                    self.view = d.view;
                    self.action(if dx < 0. { "next" } else { "prev" })?;
                }
            }
            2 | 3 => {
                self.trace_ink(&mut d, [u, w, pressure], time);
                if up {
                    self.finish_ink(d)?;
                    return Ok(());
                }
            }
            4 => {
                if first {
                    self.checkpoint()
                }
                let before = self.b().items().len();
                self.erase(d.prev, (x, y));
                self.dirty |= before != self.b().items().len();
                if up {
                    self.save()?
                }
            }
            lasso::TOOL => {
                let last = d.ink.points.last().copied().ok_or("Missing gesture")?;
                let next = [u, w, 1.];
                if (u - last[0]).hypot(w - last[1]) * d.view.z >= 1.6 || up {
                    self.board.lasso_segment(d.view, last, next, true);
                    d.ink.add(next);
                }
                if up {
                    self.lasso_select(&d.ink);
                }
            }
            lasso::MOVE => {
                if up && dx.hypot(dy) > 0.5 {
                    let (dx, dy) = self.group_delta(dx, dy);
                    self.lasso_commit(Some((dx / d.view.z, dy / d.view.z)), None)?;
                }
                self.dirty = true;
            }
            6 => {
                let mut o = Item::at(SHAPES[self.shape], Area::default(), "", self.size);
                o.gray = self.color;
                // Box and ellipse previews store bounds, not points. Anchor
                // every sample to pen-down, even when the drag changes direction.
                let (sx, sy) = d.view.from(d.start.0, d.start.1);
                let (u, w) = if self.b().is_pdf() {
                    (u, w)
                } else {
                    (u.clamp(0., SHEET.w), w.clamp(0., SHEET.h))
                };
                if self.shape < 2 {
                    o.rect = Area::between(sx, sy, u, w);
                    if up && (o.rect.w < 0.5 || o.rect.h < 0.5) {
                        self.dirty = true;
                        return Ok(());
                    }
                } else {
                    o.add([sx, sy, 1.]);
                    o.add([u, w, 1.]);
                }
                if up {
                    self.append(o)?
                } else {
                    d.ink = o;
                    self.dirty = true
                }
            }
            _ => {}
        }
        if !up {
            d.prev = (x, y);
            self.drag = Some(d)
        }
        Ok(())
    }
    fn place_text(&mut self, (x, y): (f32, f32), (u, w): (f32, f32), drag: bool) {
        if !drag {
            // A text item's wrap width often extends through empty paper.
            // Only a tap on the written portion should reopen it.
            let hit = self
                .b()
                .items()
                .iter()
                .enumerate()
                .rev()
                .find_map(|(i, o)| {
                    if o.kind != "text" || !o.rect.has(x, y) || o.size <= 0. {
                        return None;
                    }
                    let row = ((y - o.rect.y) / (1.34 * o.size)) as usize;
                    let lines = self.board.wrap(&o.text, o.rect.w, o.size, FONT);
                    let line = lines.get(row)?;
                    let dx = x - o.rect.x;
                    if dx > self.board.width(line, o.size, FONT) + 6. {
                        return None;
                    }
                    let mut at = 0;
                    for prior in &lines[..row] {
                        at += prior.len();
                        if o.text[at..].starts_with('\n') {
                            at += 1;
                        }
                    }
                    Some((
                        i,
                        at + typing::nearest(&self.board, line, dx, o.size, false),
                    ))
                });
            if let Some((i, at)) = hit {
                self.sel = Some(i);
                self.edit("editItem", "Edit text", &self.b().items()[i].text.clone());
                self.entry.cursor = at;
                return;
            }
        }
        self.sel = None;
        self.edit("text", "Add text", "");
        if drag {
            let (right, bottom) = if self.b().is_pdf() {
                (u, w)
            } else {
                (u.clamp(0., SHEET.w), w.clamp(0., SHEET.h))
            };
            self.anchor = (x.min(right), y.min(bottom));
            self.entry.box_width = Some((x - right).abs().clamp(48., SHEET.w));
        } else {
            self.anchor = (x, y);
        }
    }
    fn group_delta(&self, dx: f32, dy: f32) -> (f32, f32) {
        if !self.b().is_pdf() {
            if let Some(b) = self.lasso.bounds() {
                let z = self.view.z;
                let (x, y) = b.limit_shift(dx / z, dy / z);
                return (x * z, y * z);
            }
        }
        (dx, dy)
    }
    fn live_ink(&mut self, ink: &Item, p: Pt, q: Pt) {
        let dirty = self
            .board
            .segment(self.view, p, q, ink, ink.points.len() <= 2);
        if !self.b().is_pdf() {
            self.board.mat(self.view, dirty)
        }
        self.board.publish(dirty, true)
    }
    fn trace_ink(&mut self, d: &mut Drag, mut next: Pt, time: Option<u32>) {
        let prev = d.sample;
        let (dx, dy) = (next[0] - prev[0], next[1] - prev[1]);
        if dx.hypot(dy) < 0.14 && SHEET.has(prev[0], prev[1]) == SHEET.has(next[0], next[1]) {
            return;
        }
        if next[2] <= 0. {
            next[2] = prev[2]
        }
        d.sample = next;
        let mut start = prev;
        if d.ink.brush == Brush::Fountain {
            next[2] = d
                .dynamics
                .fountain(time, dx * d.view.z, dy * d.view.z, next[2]);
            start[2] = d.ink.points.last().map_or(next[2], |pt| pt[2]);
        }
        let (a, b) = if self.b().is_pdf() {
            (start, next)
        } else {
            let Some(pair) = SHEET.clip(start, next) else {
                return;
            };
            pair
        };
        let last = d.ink.points.last().unwrap();
        // A sample exactly on the boundary can follow a zero-length
        // clipped segment. Resume only where the last visible line ended.
        if !self.b().is_pdf() && (!SHEET.has(prev[0], prev[1]) || last[..2] != a[..2]) {
            if (b[0] - a[0]).hypot(b[1] - a[1]) < 0.001 {
                return;
            }
            let mut split = Item::at(&d.ink.kind, Area::default(), "", d.ink.size);
            split.gray = d.ink.gray;
            split.brush = d.ink.brush;
            split.add(a);
            d.fragments.push(std::mem::replace(&mut d.ink, split));
        }
        let last = *d.ink.points.last().unwrap();
        if last[0] == b[0] && last[1] == b[1] {
            if d.ink.points.len() == 1 {
                self.live_ink(&d.ink, last, last)
            }
            return;
        }
        d.ink.add(b);
        self.live_ink(&d.ink, last, b);
    }
    // Device input is already released here. Save only edits that were
    // visible before sleep. Never synthesize a tap or publish another frame.
    #[cfg(any(feature = "kindle", test))]
    pub(crate) fn sleep_contact(&mut self) -> R<()> {
        if let Some(d) = self.drag.take().filter(|d| d.cmd.is_none() && d.moved) {
            match d.tool {
                2 | 3 => self.commit_ink(d)?,
                4 => self.save()?,
                0 if d.sel.is_some() => self.save()?,
                _ => (),
            }
        }
        Ok(())
    }
    fn commit_ink(&mut self, d: Drag) -> R<()> {
        self.remember(History::Cut(self.b().items().len()));
        self.bm().items_mut().extend(d.fragments);
        self.bm().items_mut().push(d.ink);
        self.submit_ink()
    }
    fn finish_ink(&mut self, d: Drag) -> R<()> {
        let buttons = self.undo.is_empty() || !self.redo.is_empty();
        let overlaps = d.fragments.iter().chain([&d.ink]).any(|ink| {
            let r = self
                .view
                .rect(ink.rect)
                .grow(ink.footprint() * self.view.z + 1.);
            if self.focus {
                r.intersects(a(680., 928., 50., 50.))
            } else {
                r.y < 74. || r.intersects(ui::BAR.grow(4.)) || r.y + r.h > 941.
            }
        });
        let layered = self.b().layered;
        let under = layered
            && self.b().page().layers[self.b().page().active..]
                .iter()
                .any(|l| {
                    !l.hidden
                        && l.items.iter().any(|above| {
                            d.fragments.iter().chain([&d.ink]).any(|o| {
                                above
                                    .rect
                                    .grow(above.footprint() + o.footprint() + 2.)
                                    .intersects(o.rect)
                            })
                        })
                });
        let covers_rail = !self.focus
            && self.rail.area(self.b()).is_some_and(|rail| {
                d.fragments.iter().chain([&d.ink]).any(|o| {
                    self.view
                        .rect(o.rect)
                        .grow(o.footprint() * self.view.z + 4.)
                        .intersects(rail)
                })
            });
        self.commit_ink(d)?;
        self.dirty = overlaps || under || covers_rail;
        if layered && !self.focus && !self.dirty {
            self.rail
                .update_thumb(&mut self.board, &self.books[self.idx]);
        }
        if !self.dirty && buttons && !self.focus {
            let rect = a(ui::UNDO_X - 20., 14., ui::REDO_X - ui::UNDO_X + 40., 44.);
            self.board.fill(rect, BG);
            self.board.icon("undo-2", ui::UNDO_X, 36.5, 23., BLACK);
            self.board.icon("redo-2", ui::REDO_X, 36.5, 23., 174);
            self.board.publish_region(rect, 3);
        }
        Ok(())
    }
    pub fn moving_lasso(&self) -> Option<(f32, f32)> {
        let d = self
            .drag
            .as_ref()
            .filter(|d| d.tool == lasso::MOVE && d.moved)?;
        Some(self.group_delta(d.prev.0 - d.start.0, d.prev.1 - d.start.1))
    }
    #[cfg(feature = "kindle")]
    pub(crate) fn panning(&self) -> bool {
        self.view.z > 1.
            && self.menu.is_empty()
            && self
                .drag
                .as_ref()
                .is_some_and(|d| d.tool == 1 && d.moved && d.cmd.is_none())
    }
    pub fn repaint(&mut self) {
        #[cfg(feature = "kindle")]
        {
            if self.panning() && self.preview_pan() {
                return;
            }
            self.pan = None;
        }
        // A stationary repaint always supersedes the cached backdrop.
        let movement = self.moving_lasso();
        if movement.is_none() {
            self.lasso.preview = None;
        }
        if self.reset_job.is_some() {
            self.board.clear(BG);
            self.board
                .center("Clearing Folio…", 372., 462., 25., BOLD, BLACK);
            self.board.center(
                "Keep Folio open until this finishes.",
                372.,
                511.,
                18.,
                FONT,
                65,
            );
            self.board.publish(a(0., 0., 744., 992.), false);
            self.dirty = false;
            return;
        }
        if matches!(self.menu.as_str(), "edit" | "reader") {
            // The keyboard covers the complete scene. Keep its hit targets and
            // background until the keyboard layout or an overlay changes.
            if !self.type_rows() {
                self.board.clear(BG);
                self.overlay();
                self.board.publish(a(0., 0., 744., 992.), false);
            }
            self.dirty = false;
            return;
        }
        if let Some((dx, dy)) = movement {
            self.preview_group(dx, dy);
            self.dirty = false;
            return;
        }
        self.board
            .page(&self.books[self.idx], self.pdf.as_ref(), self.view);
        if let Some(d) = &self.drag {
            if d.moved && d.tool == lasso::TOOL {
                for pair in d.ink.points.windows(2) {
                    self.board.lasso_segment(d.view, pair[0], pair[1], false)
                }
            }
            if d.moved && matches!(d.tool, 2 | 3 | 6) {
                self.board.ink(&d.fragments, self.view);
                self.board.ink(std::slice::from_ref(&d.ink), self.view);
                if !self.b().is_pdf() {
                    self.board.mat(self.view, SHEET);
                }
            }
        }
        if let Some(o) = self.sel.and_then(|i| self.b().items().get(i)) {
            let r = self.view.rect(o.rect).grow(7.);
            self.board.round(r, 3., 80, 1.);
            for x in [r.x, r.x + r.w] {
                for y in [r.y, r.y + r.h] {
                    self.board.dot(x, y, 3., 25)
                }
            }
        }
        self.chrome();
        self.draw_group();
        self.overlay();
        self.board.publish(a(0., 0., 744., 992.), false);
        self.dirty = false;
        self.warm_pdf();
    }
}
impl App {
    pub fn action(&mut self, cmd: &str) -> R<()> {
        if self.reset_job.is_some() {
            return Ok(());
        }
        if self.menu == "reader" {
            return self.reader_action(cmd);
        }
        if self.menu == "edit" && self.entry.mode == "md" {
            return self.md_action(cmd);
        }
        if self.reset_form() {
            match cmd {
                "close" => {
                    self.entry = Entry::default();
                    self.show("services");
                    return Ok(());
                }
                "eraseConfirmed" => {
                    return self.begin_reset(if self.entry.mode == reset::SHARED {
                        reset::Mode::Shared
                    } else {
                        reset::Mode::Local
                    })
                }
                "return" | "done" => return Ok(()),
                _ => (),
            }
        }
        let mut parts = cmd.split(':');
        let key = parts.next().unwrap_or("");
        let val = parts.next().unwrap_or("");
        let n = val.parse::<usize>().unwrap_or(0);
        let current = self.b().pos;
        self.dirty = true;
        if !matches!(cmd, "noop" | "quit" | "close" | "more" | "dismiss") {
            self.flush_ink()?;
        }
        if self.menu == "serviceHealth" && cmd == "close" {
            self.show("updates");
            return Ok(());
        }
        if self.menu == "updates" && cmd == "close" {
            self.show("services");
            return Ok(());
        }
        if key == "update" {
            return self.update_action(val);
        }
        if self.lasso_action(cmd)?
            || self.layer_action(cmd)?
            || self.manage_action(cmd)?
            || self.vault_action(cmd)?
        {
            return Ok(());
        }
        if cmd == "close"
            && (self.menu == "connection"
                || self.menu == "edit" && self.entry.mode.starts_with("dav-"))
        {
            return self.connection_action("close");
        }
        if self.menu == "edit" && !matches!(cmd, "done" | "close") {
            let e = &mut self.entry;
            match key {
                "left" | "right" | "home" | "end" => e.navigate(key, false),
                "up" => self.move_row(-1),
                "down" => self.move_row(1),
                "pageUp" => self.move_row(-12),
                "pageDown" => self.move_row(12),
                "selectText" => {
                    e.mark = Some(0);
                    e.cursor = e.text.len();
                }
                "clear" => {
                    e.text.clear();
                    e.mark = None;
                    e.cursor = 0
                }
                "del" | "forwardDel" => {
                    let r = e.deletion(key == "forwardDel");
                    e.cursor = r.start;
                    e.text.replace_range(r, "");
                    e.mark = None;
                }
                "return" => {
                    if matches!(e.mode.as_str(), "text" | "editItem" | "inkDraft") {
                        e.insert("\n")
                    } else {
                        self.submit()?
                    }
                }
                "space" => e.insert(" "),
                "shift" => e.shift = !e.shift,
                "char" => e.insert(&cmd[5..]),
                _ => {}
            }
            return Ok(());
        }
        match key {
            "noop" => {}
            "dismiss" => self.msg.clear(),
            "close" => self.show(""),
            "quit" => self.quit = true,
            #[cfg(feature = "kindle")]
            "sleepCard" => resume::toggle_card()?,
            #[cfg(feature = "kindle")]
            "refreshPanel" => {
                self.show("");
                device::request_refresh();
            }
            "library" | "services" | "search" | "files" | "review" | "tasks" | "stars" | "ask"
            | "settings" | "more" | "links" | "vault" | "pages" | "help" | "shapes" => {
                self.show(key)
            }
            "moreRows" => {
                if self.board.hits.iter().any(|(_, c)| c == "moreRows") {
                    self.offset += ui::row_limit(&self.menu)
                }
            }
            "lessRows" => self.offset = self.offset.saturating_sub(ui::row_limit(&self.menu)),
            "open" => self.go(n, parts.next().unwrap_or("0").parse()?, true)?,
            "back" => {
                if let Some((id, pos, view)) = self.back.pop() {
                    self.go(id, pos, false)?;
                    self.view = view
                }
            }
            "prev" => {
                if current > 0 {
                    self.go(self.idx, current - 1, false)?
                }
            }
            "next" => {
                if current + 1 < self.b().pages.len() {
                    self.go(self.idx, current + 1, false)?
                }
            }
            "focus" => {
                self.focus = !self.focus;
                self.show("")
            }
            "star" => {
                self.bm().star = !self.b().star;
                self.save()?
            }
            "out" | "in" => {
                let step = if cmd == "in" { 0.25 } else { -0.25 };
                self.view.zoom(self.view.z + step);
                if !self.b().is_pdf() || self.view.z <= 1. {
                    self.view.bound();
                }
            }
            "reset" => self.view = View::default(),
            "fitContent" => {
                if !self.b().writable() {
                    return Err("Show this layer before editing".into());
                }
                if let Some(bounds) = self.b().overflow() {
                    let target = SHEET.grow(-18.);
                    let scale = (target.w / bounds.w.max(1.))
                        .min(target.h / bounds.h.max(1.))
                        .min(1.);
                    let offset = |p: f32, len: f32, max: f32| {
                        let start = (p * scale).clamp(18., (max - 18. - len * scale).max(18.));
                        start - p * scale
                    };
                    let dx = offset(bounds.x, bounds.w, SHEET.w);
                    let dy = offset(bounds.y, bounds.h, SHEET.h);
                    self.checkpoint();
                    for item in self.bm().items_mut() {
                        let r = item.rect;
                        item.rect = a(r.x * scale, r.y * scale, r.w * scale, r.h * scale);
                        item.size *= scale;
                        for p in &mut item.points {
                            p[0] *= scale;
                            p[1] *= scale;
                        }
                        item.shift(dx, dy);
                    }
                    self.lasso.clear();
                    self.sel = None;
                    self.view = View::default();
                    self.show("");
                    self.save()?;
                }
            }
            "add" => {
                let mut next = Page::default();
                if self.b().layered {
                    next.upgrade()
                }
                self.bm().pages.push(next);
                self.go(self.idx, self.b().pages.len() - 1, true)?;
                self.save()?
            }
            "undo" | "redo" => {
                let new = if key == "undo" {
                    self.undo.pop()
                } else {
                    self.redo.pop()
                };
                if let Some((at, v)) = new {
                    self.clear_picks();
                    let p = self.bm().page_mut();
                    p.active = at.min(p.layers.len());
                    let inverse = v.apply(p);
                    p.active = at.min(p.layers.len());
                    let old = (at, inverse);
                    self.rail.reveal(self.books[self.idx].page());
                    if key == "undo" {
                        self.redo.push(old)
                    } else {
                        self.undo.push(old)
                    }
                    self.sel = None;
                    self.save()?
                }
            }
            "tool" => {
                self.sel = None;
                if n == 8 {
                    self.show("palette")
                } else if n == 2 && self.tool == 2 {
                    self.show("weight")
                } else if n == 6 {
                    self.tool = n;
                    self.show("shapes")
                } else {
                    self.tool = n;
                    if n == lasso::TOOL {
                        self.say("Loop around ink, then drag inside to move")
                    }
                    if n == 7 {
                        self.say("Tap the page to place a notebook link")
                    }
                }
            }
            "palette" => {
                self.color = [20, 90, 149, 234][n];
                self.tool = 2;
                self.show("")
            }
            "weight" | "brush" => {
                if key == "weight" {
                    self.size = WEIGHTS[n]
                } else {
                    self.brush = BRUSHES[n]
                }
                self.tool = 2;
                self.show("");
                put(
                    &root().join("pen.json"),
                    &serde_json::to_vec(&json!({"brush":self.brush,"width":self.size}))?,
                )?;
            }
            "shape" => {
                self.shape = n;
                self.tool = 6;
                self.show("")
            }
            "paper" if val.is_empty() => self.show("paper"),
            "paper" => {
                self.bm().paper = PAPERS[n].into();
                self.show("");
                self.save()?
            }
            "deselect" => self.sel = None,
            "duplicate" | "remove" | "editItem" => {
                if let Some(i) = self.sel {
                    let mut item = self.b().items()[i].clone();
                    if key == "editItem" {
                        self.edit("editItem", "Edit text", &item.text)
                    } else {
                        self.checkpoint();
                        if key == "remove" {
                            self.bm().items_mut().remove(i);
                            self.sel = None
                        } else {
                            let (tx, ty) = if self.b().is_pdf() {
                                (24., 24.)
                            } else {
                                item.rect.limit_shift(24., 24.)
                            };
                            item.shift(tx, ty);
                            self.bm().items_mut().push(item);
                            self.sel = Some(self.b().items().len() - 1)
                        }
                        self.save()?
                    }
                }
            }
            "new" => self.edit("new", "New notebook", ""),
            "task" => self.edit("task", "Add task", ""),
            "find" => self.edit("find", "Search notebooks", ""),
            "folder" => self.edit("folder", "Folder", &self.b().folder.clone()),
            "rename" => self.edit("rename", "Rename notebook", &self.b().title.clone()),
            "today" => {
                let title = today();
                if let Some(i) = self
                    .books
                    .iter()
                    .position(|b| b.folder == "Journal" && b.title == title)
                {
                    self.go(i, self.books[i].pos, true)?
                } else {
                    let mut b = Book::new("Journal", &title);
                    b.items_mut()
                        .push(Item::at("heading", a(55., 116., 610., 56.), &title, 43.));
                    self.add_book(b)?;
                }
            }
            "pickHere" => {
                self.anchor = (-1., -1.);
                self.show("pick")
            }
            "web" => {
                if let Some((_, u)) = self.pdf.as_ref().and_then(|p| p.web.get(n)) {
                    self.url = u.clone();
                    self.show("web")
                }
            }
            "browse" => {
                #[cfg(windows)]
                panel::browse(&self.url)?;
                #[cfg(target_os = "macos")]
                if !Command::new("/usr/bin/open")
                    .arg(&self.url)
                    .status()?
                    .success()
                {
                    return Err("Unable to open this URL".into());
                }
                self.show("")
            }
            "choosePage" => {
                self.pick_id = n;
                self.show("choosePage")
            }
            "attach" => {
                let page = parts.next().and_then(|s| s.parse::<usize>().ok());
                let id = self.books[n].id.clone();
                if self.anchor.0 < 0. {
                    if !self.b().links.contains(&id) {
                        self.bm().links.push(id)
                    }
                    self.save()?
                } else {
                    let t = if let Some(i) = page.filter(|_| self.books[n].pages.len() > 1) {
                        format!("{}@{}|p. {} · {}", id, i, i + 1, self.books[n].title)
                    } else {
                        format!("{}|{}", id, self.books[n].title)
                    };
                    self.append(Item::at(
                        "link",
                        a(self.anchor.0.min(530.), self.anchor.1, 205., 31.),
                        &t,
                        17.,
                    ))?
                }
                self.tool = 2;
                self.show("")
            }
            "file" => self.import(&root().join(&self.files[n]))?,
            "vaultFile" => {
                let name = self.files.get(n).ok_or("Open this folder again")?.clone();
                if name.to_ascii_lowercase().ends_with(".svg") {
                    self.add_book(store::read_ink(&vault::path(&name)?)?)?;
                } else {
                    self.vault.trail.clear();
                    self.vault.scroll = self.offset;
                    self.open_markdown(&name, 0, "")?;
                }
            }
            "both" => {
                let msg = keep_both(&self.files[n])?;
                self.reload_bin()?;
                self.show("review");
                self.say(&msg)
            }
            "done" => self.submit()?,
            "clearDevice" => self.reset_prompt(false)?,
            "clearShared" => self.reset_prompt(true)?,
            "connection" => self.open_connection()?,
            "pdfSync" => {
                if self.job.is_some() {
                    return Err("Wait for sync to finish".into());
                }
                let file = root().join("folio.json");
                let mut cfg = jsonfile(&file)?;
                cfg["sync_pdfs"] = json!(!self.pdf_sync);
                put(&file, &serde_json::to_vec_pretty(&cfg)?)?;
                self.pdf_sync = !self.pdf_sync;
                if self.pdf_sync {
                    self.changed = Some(Instant::now());
                    if self.sync {
                        self.due = Instant::now() + Duration::from_secs(2);
                    }
                    self.say("Syncing existing and new PDF notebooks");
                } else {
                    self.say("PDF sync paused · copies kept");
                }
            }
            "dav" => self.connection_action(val)?,
            "sync" if self.library.sync_job => (),
            "sync" if !self.sync => self.open_connection()?,
            "export" | "sync" => {
                self.show("");
                self.run(key, "")?;
                self.library.sync_indicator = self.library.sync_job;
            }
            "ai" => {
                self.show("");
                self.run(val, "")?
            }
            "question" => self.edit("question", "Ask about this page’s ink", ""),
            _ => {}
        }
        Ok(())
    }
    fn submit(&mut self) -> R<()> {
        if self.entry.mode.starts_with("dav-") {
            return self.commit_field();
        }
        let mode = self.entry.mode.clone();
        let text = self.entry.text.clone();
        let t = text.trim();
        if t.is_empty() && mode != "vaultSearch" {
            return Err("Enter some text first".into());
        }
        match mode.as_str() {
            "new" => {
                let folder = if self.b().folder == "PDFs" {
                    "Notes"
                } else {
                    &self.b().folder
                };
                let book = Book::new(folder, t);
                self.add_book(book)?;
                return Ok(());
            }
            "find" => {
                self.query = t.to_lowercase();
                self.show("search");
                return Ok(());
            }
            "layerName" => return self.rename_layer(t),
            "folder" => self.bm().folder = t.into(),
            "rename" => self.bm().title = t.into(),
            "vaultSearch" => {
                self.vault.filter = t.to_lowercase();
                self.show("vault");
                return Ok(());
            }
            "newmd" | "newFolder" => return self.create_vault_item(t, mode == "newFolder"),
            "question" => {
                self.show("");
                return self.run("ask", t);
            }
            "text" => {
                let (x, y) = self.anchor;
                let width = self
                    .entry
                    .box_width
                    .unwrap_or_else(|| (708. - x).clamp(100., 708.));
                let x = if self.b().is_pdf() {
                    x
                } else {
                    x.min(SHEET.w - width)
                };
                let height = 28. * self.board.wrap(t, width, 20., FONT).len() as f32;
                self.append(Item::at("text", a(x, y, width, height), t, 20.))?;
                self.tool = 2
            }
            "editItem" => {
                if let Some(i) = self.sel {
                    let mut o = self.b().items()[i].clone();
                    if o.kind == "text" {
                        let h =
                            self.board.wrap(t, o.rect.w, o.size, FONT).len() as f32 * o.size * 1.34;
                        if !self.b().is_pdf() {
                            if h > SHEET.h {
                                return Err("Text exceeds one page".into());
                            }
                            o.rect.y = o.rect.y.min(SHEET.h - h);
                        }
                        o.rect.h = h;
                    }
                    o.text = t.into();
                    self.checkpoint();
                    self.bm().items_mut()[i] = o
                }
            }
            "task" => {
                let y = self
                    .b()
                    .items()
                    .iter()
                    .filter(|o| o.kind == "task")
                    .map(|o| o.rect.y + 58.75)
                    .fold(137., f32::max);
                if y > 815. {
                    self.action("add")?;
                }
                self.append(Item::at(
                    "task",
                    a(87., if y > 815. { 137. } else { y }, 517., 43.),
                    t,
                    27.6,
                ))?;
            }
            _ => {}
        }
        self.show("");
        self.save()
    }
    pub fn key(&mut self, k: u32, m: u32) -> R<()> {
        if self.drag.is_some() {
            return Ok(());
        }
        let ch = [
            (2, "1234567890-="),
            (16, "qwertyuiop[]"),
            (30, "asdfghjkl;'"),
            (44, "zxcvbnm,./"),
        ]
        .iter()
        .find_map(|(base, s)| k.checked_sub(*base).and_then(|i| s.chars().nth(i as usize)));
        if self.menu == "reader" {
            return self.action(match k {
                1 => "close",
                103..=105 => "lessRows",
                106 | 109 | 108 | 57 => "moreRows",
                18 => "mdEdit",
                13 => "readPlus",
                12 => "readMinus",
                _ => "noop",
            });
        }
        if self.menu == "vault"
            && k == 1
            && !self.library.selecting
            && (!self.vault.dir.is_empty() || !self.vault.filter.is_empty())
        {
            return self.action("vaultUp");
        }
        if self.menu == "edit" && self.entry.mode == "md" {
            if let Some(cmd) = mdedit::key(k, m) {
                return self.action(cmd);
            }
        }
        if self.reviewing_ink() && self.menu != "edit" {
            return self.action(match k {
                1 => "close",
                105 | 104 => "lessRows",
                106 | 109 => "moreRows",
                _ => "noop",
            });
        }
        if k == 1 {
            if !self.menu.is_empty() {
                return self.action("close");
            }
            if self.lasso.bounds().is_some() || self.paste_target.is_some() {
                return self.action("deselect");
            }
            if self.focus {
                return self.action("focus");
            }
            if self.sel.is_some() {
                return self.action("deselect");
            }
            return self.action("back");
        }
        if self.menu == "edit" {
            if !self.reset_form() && m & 2 != 0 && matches!(k, 102 | 105..=107) {
                self.entry.navigate(
                    match k {
                        102 => "home",
                        105 => "left",
                        106 => "right",
                        _ => "end",
                    },
                    true,
                );
                self.dirty = true;
                return Ok(());
            }
            if let Some(c) = ch {
                if m & 1 == 0 {
                    return self.action(&format!(
                        "char:{}",
                        if m & 2 != 0 { ui::shift(c) } else { c }
                    ));
                }
            }
            return self.action(match k {
                30 if m & 1 != 0 && !self.reset_form() => "selectText",
                14 => "del",
                111 => "forwardDel",
                103 => "up",
                108 => "down",
                104 => "pageUp",
                109 => "pageDown",
                28 if m & 1 != 0 => "done",
                28 => "return",
                57 => "space",
                102 => "home",
                107 => "end",
                105 => "left",
                106 => "right",
                _ => "noop",
            });
        }
        if matches!(self.menu.as_str(), "layerDelete" | "layerUpgrade") {
            return Ok(());
        }
        if m & 1 != 0 && self.menu.is_empty() {
            if self.lasso.bounds().is_some() && matches!(k, 45 | 46) {
                return self.action(if k == 45 { "inkCut" } else { "inkCopy" });
            }
            if k == 47 && self.clipboard.is_some() {
                self.paste_target = Some((372., 496.));
                return self.action("inkPaste");
            }
        }
        if m & 1 != 0 {
            return self.action(match k {
                44 if m & 2 != 0 => "redo",
                44 => "undo",
                49 => "new",
                31 => "sync",
                37 => "find",
                _ => "noop",
            });
        }
        if !self.menu.is_empty() {
            return self.action(match k {
                105 => "lessRows",
                106 => "moreRows",
                _ => "noop",
            });
        }
        self.action(match k {
            105 | 104 => "prev",
            106 | 109 => "next",
            14 | 111 => "remove",
            47 => "tool:0",
            34 => "tool:9",
            35 => "tool:1",
            25 if self.tool == 2 => "noop",
            25 => "tool:2",
            50 => "tool:3",
            18 => "tool:4",
            20 => "tool:5",
            38 => "tool:7",
            33 => "focus",
            12 => "out",
            13 => "in",
            11 => "reset",
            15 => "library",
            _ => "noop",
        })
    }
}
fn today() -> String {
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let time = libc::time(std::ptr::null_mut());
        #[cfg(unix)]
        libc::localtime_r(&time, &mut tm);
        #[cfg(windows)]
        libc::localtime_s(&mut tm, &time);
        format!(
            "{}-{:02}-{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday
        )
    }
}
