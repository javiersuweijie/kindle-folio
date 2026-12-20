use super::*;
use std::collections::BTreeMap;
pub const HOLD: Duration = Duration::from_millis(550);
pub type Items = BTreeMap<String, String>;
pub struct Library {
    pub bin: trash::Bin,
    pub checked: Instant,
    pub sync_job: bool,
    pub sync_indicator: bool,
    pub selecting: bool,
    pub selected: Items,
    pub all: Items,
    pub confirm: bool,
}
impl Library {
    pub fn new(bin: trash::Bin) -> Self {
        Self {
            bin,
            checked: Instant::now(),
            sync_job: false,
            sync_indicator: false,
            selecting: false,
            selected: Items::new(),
            all: Items::new(),
            confirm: false,
        }
    }
    pub fn clear(&mut self) {
        self.selecting = false;
        self.selected.clear();
        self.confirm = false;
        self.all.clear()
    }
}
pub fn blank() -> Book {
    let mut b = Book::new("Notes", "Untitled");
    b.demo = true;
    b
}
pub fn supports(menu: &str) -> bool {
    matches!(
        menu,
        "library" | "stars" | "search" | "vault" | "files" | "trash"
    )
}
impl App {
    pub fn empty_sheet(&self, b: &Book) -> bool {
        b.demo && b.id.contains('-') && b.title == "Untitled" && !b.layered && b.items().is_empty()
    }
    pub fn reload_bin(&mut self) -> R<()> {
        let state = trash::load()?;
        let changed = state.records != self.library.bin.records;
        self.library.bin = state;
        self.layout = layout::Layout::load()?;
        let current = self.b().id.clone();
        let mut add = vec![];
        let mut refresh_pdf = false;
        // A sync can replace a companion while the notebook is open.
        {
            for b in &mut self.books {
                if (!b.pdf.is_empty() && !self.pdf_sync)
                    || self.library.bin.blocked(&trash::book_key(&b.id))
                {
                    continue;
                }
                let flag = root().join("pdf-reload").join(&b.id);
                if !flag.is_file() {
                    continue;
                }
                let file = root().join("books").join(format!("{}.json", b.id));
                if let Ok(next) = Book::load(&file) {
                    let _ = fs::remove_file(flag);
                    if next.id == b.id
                        && next.pdf == b.pdf
                        && pdfsync::encode(b)? != pdfsync::encode(&next)?
                    {
                        refresh_pdf |= current == b.id;
                        self.dirty = true;
                        *b = next;
                    }
                }
            }
        }
        if refresh_pdf {
            self.clear_picks();
            self.discard_layer_dialog();
            self.rail.reveal(self.books[self.idx].page());
            self.undo.clear();
            self.redo.clear();
            self.sel = None;
            self.load_pdf()?;
            self.dirty = true;
        }
        for item in fs::read_dir(root().join("books"))?.flatten() {
            let p = item.path();
            if p.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let id = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            if !self.books.iter().any(|b| b.id == id)
                && !self.library.bin.blocked(&trash::book_key(id))
            {
                if let Ok(book) = Book::load(&p) {
                    let _ = fs::remove_file(root().join("pdf-reload").join(id));
                    add.push(book)
                }
            }
        }
        let has_new = !add.is_empty();
        let len = self.books.len();
        let empty = has_new && self.empty_sheet(self.b());
        self.books.retain(|b| {
            !self.library.bin.blocked(&trash::book_key(&b.id)) && !(empty && b.id == current)
        });
        let removed = self.books.len() != len;
        self.books.extend(add);
        if removed || has_new {
            self.back.clear();
            if self.books.is_empty() {
                self.books.push(blank());
            }
            if let Some(i) = self.books.iter().position(|b| b.id == current) {
                self.idx = i
            } else {
                self.idx = 0;
                self.clear_picks();
                self.discard_layer_dialog();
                self.sel = None;
                self.undo.clear();
                self.redo.clear();
                self.pdf_cache.clear();
                self.pdf = None;
                self.view = View::default();
                self.focus = false;
                if self.menu == "edit" && self.entry.mode != "md" {
                    if !self.entry.text.is_empty()
                        && matches!(
                            self.entry.mode.as_str(),
                            "editItem" | "task" | "text" | "heading" | "rename"
                        )
                    {
                        put(
                            &notes()
                                .join("Recovered")
                                .join(format!("Draft {}.md", unique())),
                            self.entry.text.as_bytes(),
                        )?;
                    }
                    if !self.entry.mode.starts_with("dav-") {
                        self.show("library");
                    }
                }
                self.load_pdf()?;
            }
            if matches!(self.menu.as_str(), "choosePage" | "pick") {
                self.show("library")
            }
            self.dirty = true;
        }
        if changed || has_new || matches!(self.menu.as_str(), "vault" | "review" | "files") {
            if matches!(self.menu.as_str(), "vault" | "review" | "files") {
                let menu = self.menu.clone();
                self.show(&menu);
            }
            self.library.clear();
            self.offset = 0;
            self.dirty = true;
        }
        Ok(())
    }
    pub fn row_identity(&self, cmd: &str) -> Option<(String, String)> {
        let mut parts = cmd.split(':');
        let action = parts.next()?;
        match action {
            "open" if matches!(self.menu.as_str(), "library" | "stars" | "search" | "files") => {
                let b = self.books.get(parts.next()?.parse::<usize>().ok()?)?;
                if self.empty_sheet(b) {
                    return None;
                }
                Some((trash::book_key(&b.id), b.title.clone()))
            }
            "vaultFile" if self.menu == "vault" => {
                let rel = self.files.get(parts.next()?.parse::<usize>().ok()?)?;
                let k = trash::identity(self.layout.wire(rel));
                let title = k
                    .strip_prefix("b:")
                    .and_then(|id| {
                        self.books
                            .iter()
                            .find(|b| b.id == id)
                            .map(|b| b.title.as_str())
                            .or_else(|| self.layout.title(id))
                    })
                    .unwrap_or(rel)
                    .to_owned();
                Some((k, title))
            }
            "recover" if self.menu == "trash" => {
                let k = cmd.strip_prefix("recover:")?;
                let r = self.library.bin.records.get(k)?;
                Some((k.into(), r.title.clone()))
            }
            _ => None,
        }
    }
    pub fn held_row(&mut self) {
        let cmd = self
            .drag
            .as_ref()
            .filter(|d| !d.cancelled && d.since.elapsed() >= HOLD)
            .and_then(|d| d.cmd.clone());
        if let Some(cmd) = cmd {
            if self.select_row(&cmd, true) {
                self.drag.as_mut().unwrap().cmd = Some("noop".into())
            }
        }
    }
    pub fn select_row(&mut self, cmd: &str, hold: bool) -> bool {
        if hold {
            if let Some(i) = cmd.strip_prefix("layer:").and_then(|s| s.parse().ok()) {
                self.edit_layer(i);
                return true;
            }
        }
        if self.library.confirm {
            return false;
        }
        let Some((key, title)) = self.row_identity(cmd) else {
            return false;
        };
        if !hold && !self.library.selecting && self.menu != "trash" {
            return false;
        }
        self.library.selecting = true;
        if self.library.selected.remove(&key).is_none() {
            self.library.selected.insert(key, title);
        }
        self.dirty = true;
        true
    }
    pub fn manage_action(&mut self, cmd: &str) -> R<bool> {
        if self.library.confirm {
            match cmd {
                "acceptTrash" => {
                    if self.job.is_some() {
                        return Err("Let the current transfer finish and try again".into());
                    }
                    let count = self.library.selected.len();
                    let restore = self.menu == "trash";
                    if count == 0 {
                        return Ok(true);
                    }
                    let result = trash::change(&self.library.selected, restore);
                    self.library.confirm = false;
                    self.reload_bin()?;
                    result?;
                    self.show(if restore {
                        "trash"
                    } else if self.menu == "vault" {
                        "vault"
                    } else {
                        "library"
                    });
                    let verb = if restore {
                        "Restored"
                    } else {
                        "Moved to Trash"
                    };
                    self.say(&format!("{verb} · {count}"));
                    self.changed = Some(Instant::now());
                    if self.sync {
                        self.due = Instant::now() + Duration::from_secs(1)
                    }
                }
                "cancelTrash" | "close" => self.library.confirm = false,
                _ => {}
            }
            return Ok(true);
        }
        if self.select_row(cmd, false) {
            return Ok(true);
        }
        match cmd {
            "trash" => {
                self.library.bin = trash::load()?;
                self.show("trash");
            }
            "currentTrash" => {
                let k = trash::book_key(&self.b().id);
                let title = self.b().title.clone();
                self.library.selected.insert(k, title);
                self.library.confirm = true;
            }
            "selectMode" => self.library.selecting = true,
            "stopSelect" => self.library.clear(),
            "selectAll" => {
                if self.library.selected.len() == self.library.all.len() {
                    self.library.selected.clear()
                } else {
                    self.library.selected = self.library.all.clone();
                }
            }
            "confirmTrash" => {
                if !self.library.selected.is_empty() {
                    self.library.confirm = true
                }
            }
            "close" if self.library.selecting => self.library.clear(),
            _ => return Ok(false),
        }
        Ok(true)
    }
    pub fn selection_footer(&mut self) {
        let waiting = self.sync && self.library.bin.pending();
        let g = &mut self.board;
        let bin = self.menu == "trash";
        let n = self.library.selected.len();
        if self.library.selecting {
            g.fill(a(0., 903., 420., 89.), BG);
            g.fill(a(20., 903., 376., 1.), 155);
            let label = if n > 0 && n == self.library.all.len() {
                "Clear all"
            } else {
                "Select all"
            };
            g.text(label, 26., 953., 16., BOLD, 21);
            g.hit(a(10., 911., 127., 68.), "selectAll");
            let r = a(154., 920., 244., 54.);
            g.round(r, 12., if n == 0 { 173 } else { BLACK }, 0.);
            let verb = if bin { "Restore" } else { "Move to Trash" };
            g.center(&format!("{verb} ({n})"), 276., 953., 17., BOLD, 255);
            g.hit(r, "confirmTrash");
        } else if bin {
            g.fill(a(24., 907., 371., 1.), 169);
            g.text("Tap notes to restore them.", 25., 941., 16., FONT, 42);
            g.text(
                if waiting {
                    "Changes waiting to sync"
                } else {
                    "Trash is kept for 30 days."
                },
                25.,
                968.,
                16.,
                FONT,
                74,
            );
        } else if self.menu == "library" {
            g.fill(a(21., 905., 376., 1.), 169);
            g.icon("settings", 36., 948., 22., BLACK);
            g.text("Settings", 65., 954., 17., BOLD, BLACK);
            if self.updates.badge() {
                g.dot(150., 948., 4., BLACK);
            }
            g.icon("chevron-right", 383., 948., 19., BLACK);
            g.hit(a(6., 909., 409., 78.), "settings");
        } else if self.menu == "vault" {
            g.fill(a(21., 905., 376., 1.), 169);
            g.icon("trash-2", 36., 948., 21., BLACK);
            g.text("Trash", 58., 954., 17., BOLD, BLACK);
            let n = self
                .library
                .bin
                .records
                .values()
                .filter(|e| e.visible(stamp()))
                .count();
            if n > 0 {
                g.text(&n.to_string(), 114., 954., 16., FONT, 68);
            }
            g.hit(a(7., 909., 154., 78.), "trash");
            g.text(
                if self.job.is_some() {
                    "Working…"
                } else if waiting {
                    "Waiting to sync"
                } else {
                    "Hold a note to select"
                },
                209.,
                954.,
                15.,
                FONT,
                65,
            );
        }
    }
    pub fn confirm_trash(&mut self) {
        let restore = self.menu == "trash";
        let n = self.library.selected.len();
        let g = &mut self.board;
        g.hit(a(0., 0., 744., 992.), "cancelTrash");
        let r = a(89., 321., 566., 329.);
        g.round(r, 20., BG, 0.);
        g.round(r, 20., BLACK, 1.4);
        g.hit(r, "noop");
        let heading = if restore {
            format!("Restore {n} note{}?", if n == 1 { "" } else { "s" })
        } else {
            format!("Move {n} note{} to Trash?", if n == 1 { "" } else { "s" })
        };
        g.text(&heading, 121., 375., 25., BOLD, BLACK);
        let labels = self
            .library
            .selected
            .values()
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let labels = g.fit(&labels, 489., 17., BOLD);
        g.text(&labels, 121., 416., 17., BOLD, 56);
        let description = if restore {
            "Restored notes return to their original location. Synced copies return on the next sync."
        } else {
            "You have 30 days to restore these notes. This includes their linked ink previews. The change applies to connected devices on sync."
        };
        for (i, t) in g.wrap(description, 494., 17., FONT).iter().enumerate() {
            g.text(t, 121., 461. + 27. * i as f32, 17., FONT, 54);
        }
        for (x, k, label) in [
            (121., "cancelTrash", "Cancel"),
            (
                377.,
                "acceptTrash",
                if restore { "Restore" } else { "Move to Trash" },
            ),
        ] {
            let r = a(x, 560., 241., 57.);
            g.round(r, 12., BLACK, if x == 121. { 1. } else { 0. });
            g.center(
                label,
                x + 120.,
                596.,
                17.,
                BOLD,
                if x == 121. { BLACK } else { 255 },
            );
            g.hit(r, k)
        }
    }
}
