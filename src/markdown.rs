// Layout is built once per revision/size. Page turns only paint the visible
// rows. Source offsets keep the preview, task markers and editor together.
use super::*;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
const LEFT: f32 = 49.;
const RIGHT: f32 = 695.;
const TOP: f32 = 100.;
const BOTTOM: f32 = 897.;
const LIMIT: usize = 256_000;

#[derive(Clone, Copy, Default, PartialEq)]
struct Style {
    bold: bool,
    italic: bool,
    code: bool,
    strike: bool,
    link: Option<usize>,
}
struct Run {
    x: f32,
    text: String,
    style: Style,
}
enum Block {
    Text {
        runs: Vec<Run>,
        size: f32,
        quote: bool,
        code: bool,
        task: Option<(usize, bool)>,
    },
    Image(usize),
    Rule,
    Table(Vec<String>, bool),
}
pub struct Row {
    at: usize,
    y: f32,
    h: f32,
    block: Block,
}
#[derive(Default)]
pub struct Reader {
    pub page: usize,
    pub pages: Vec<Vec<Row>>,
    links: Vec<String>,
    headings: Vec<(String, usize)>,
    pub preview: bool,
    contents: bool,
    expanded: Option<usize>,
}
impl Reader {
    pub fn start(&self) -> usize {
        self.pages
            .get(self.page)
            .and_then(|p| p.first())
            .map_or(0, |r| r.at)
    }
    fn locate(&self, at: usize) -> usize {
        self.pages
            .iter()
            .rposition(|p| p.first().is_some_and(|r| r.at <= at))
            .unwrap_or(0)
    }
}
struct Flow<'a> {
    board: &'a Board,
    reader: Reader,
    y: f32,
    x: f32,
    at: usize,
    gap: f32,
    base: f32,
    size: f32,
    lists: Vec<Option<u64>>,
    quote: usize,
    code: bool,
    runs: Vec<Run>,
    task: Option<(usize, bool)>,
    style: Style,
}
impl Flow<'_> {
    fn margin(&self) -> f32 {
        LEFT + 32. * self.lists.len().min(8) as f32 + if self.quote > 0 { 24. } else { 0. }
    }
    fn push(&mut self, h: f32, block: Block) {
        if self.y + self.gap + h > BOTTOM && self.y > TOP {
            self.reader.pages.push(vec![]);
            self.y = TOP;
        }
        if self.y > TOP {
            self.y += self.gap
        }
        self.gap = 0.;
        self.reader.pages.last_mut().unwrap().push(Row {
            at: self.at,
            y: self.y,
            h,
            block,
        });
        self.y += h;
    }
    fn end(&mut self, space: f32) {
        if !self.runs.is_empty() || self.task.is_some() {
            let runs = std::mem::take(&mut self.runs);
            let task = self.task.take();
            self.push(
                self.size * 1.48 + 2.,
                Block::Text {
                    runs,
                    size: self.size,
                    quote: self.quote > 0,
                    code: self.code,
                    task,
                },
            );
        }
        self.x = self.margin();
        self.gap = self.gap.max(space)
    }
    fn text(&mut self, t: &str, at: usize) {
        let f = usize::from(self.style.bold);
        let mut offset = at;
        for word in t.split_inclusive([' ', '\t', '\n']) {
            let word = if word == "\t" { "    " } else { word };
            if self.x > self.margin() + 0.5 {
                // A Chinese paragraph can be one unbroken word. Fill the
                // remaining line instead of pushing the entire run down.
                let width = self.board.width(word.trim_end(), self.size, f);
                if width <= RIGHT - self.margin() && self.x + width > RIGHT {
                    self.end(0.);
                }
            }
            for c in word.chars() {
                if c == '\n' {
                    if self.runs.is_empty() {
                        self.gap += self.size;
                    }
                    self.end(0.);
                    self.gap = self.gap.min(50.);
                    offset += 1;
                    continue;
                }
                let c = if c == '\t' { ' ' } else { c };
                let w = self.board.width(c.encode_utf8(&mut [0; 4]), self.size, f);
                if self.x + w > RIGHT && !c.is_whitespace() {
                    self.end(0.)
                }
                if self.runs.is_empty() && self.task.is_none() {
                    self.at = offset;
                }
                if self.runs.last().is_none_or(|r| r.style != self.style) {
                    self.runs.push(Run {
                        x: self.x,
                        text: String::new(),
                        style: self.style,
                    })
                }
                self.runs.last_mut().unwrap().text.push(c);
                self.x += w;
                offset += c.len_utf8()
            }
        }
    }
    fn table(&mut self, cells: &[String], header: bool) {
        for group in cells.chunks(5) {
            let w = (RIGHT - LEFT) / group.len() as f32;
            let lines: Vec<_> = group
                .iter()
                .map(|s| self.board.wrap(s, w - 19., 16., usize::from(header)))
                .collect();
            for i in 0..lines.iter().map(Vec::len).max().unwrap_or(1).max(1) {
                self.push(
                    29.,
                    Block::Table(
                        lines
                            .iter()
                            .map(|v| v.get(i).cloned().unwrap_or_default())
                            .collect(),
                        header,
                    ),
                )
            }
        }
    }
}
fn layout(g: &Board, src: &str, level: i8) -> Reader {
    let base = 20. + level as f32 * 2.;
    let mut f = Flow {
        board: g,
        reader: Reader {
            pages: vec![vec![]],
            ..Default::default()
        },
        x: LEFT,
        y: TOP,
        at: 0,
        gap: 0.,
        base,
        size: base,
        lists: vec![],
        quote: 0,
        code: false,
        runs: vec![],
        task: None,
        style: Style::default(),
    };
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_WIKILINKS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut cells = vec![];
    let (mut table, mut image, mut meta, mut heading) = (false, false, false, false);
    let mut label = String::new();
    let mut head_at = 0;
    for (ev, range) in Parser::new_ext(src, options).into_offset_iter() {
        let at = range.start;
        if meta {
            if matches!(ev, Event::End(TagEnd::MetadataBlock(_))) {
                meta = false
            }
            continue;
        }
        if image {
            if matches!(ev, Event::End(TagEnd::Image)) {
                image = false
            }
            continue;
        }
        if table {
            match ev {
                Event::Start(Tag::TableCell) => cells.push(String::new()),
                Event::Text(t) | Event::Code(t) => {
                    if let Some(c) = cells.last_mut() {
                        c.push_str(&t)
                    }
                }
                Event::End(kind @ (TagEnd::TableHead | TagEnd::TableRow)) => {
                    f.at = at;
                    f.table(&cells, kind == TagEnd::TableHead);
                    cells.clear()
                }
                Event::End(TagEnd::Table) => {
                    table = false;
                    f.end(17.)
                }
                _ => (),
            }
            continue;
        }
        match ev {
            Event::Start(t) => match t {
                Tag::MetadataBlock(_) => meta = true,
                Tag::Heading { level, .. } => {
                    f.end(17.);
                    f.size = base
                        + match level as u8 {
                            1 => 14.,
                            2 => 7.,
                            3 => 3.,
                            _ => 0.,
                        };
                    f.style.bold = true;
                    label.clear();
                    head_at = at
                        + src[range.clone()]
                            .chars()
                            .take_while(|c| matches!(c, '#' | ' '))
                            .count();
                    heading = true;
                }
                Tag::BlockQuote(_) => {
                    f.end(9.);
                    f.quote += 1;
                    f.x = f.margin()
                }
                Tag::List(start) => {
                    f.end(7.);
                    f.lists.push(start);
                    f.x = f.margin()
                }
                Tag::Item => {
                    f.end(3.);
                    f.at = at;
                    let marker = match f.lists.last_mut() {
                        Some(Some(n)) => {
                            let v = format!("{}.", *n);
                            *n = n.saturating_add(1);
                            v
                        }
                        _ => "•".into(),
                    };
                    f.runs.push(Run {
                        x: f.margin() - 29.,
                        text: marker,
                        style: Style::default(),
                    })
                }
                Tag::CodeBlock(_) => {
                    f.end(9.);
                    f.code = true;
                    f.size = f.base - 2.;
                }
                Tag::Strong => f.style.bold = true,
                Tag::Emphasis => f.style.italic = true,
                Tag::Strikethrough => f.style.strike = true,
                Tag::Link { dest_url, .. } => {
                    f.style.link = Some(f.reader.links.len());
                    f.reader.links.push(dest_url.to_string());
                }
                Tag::Image { dest_url, .. } => {
                    f.end(4.);
                    image = true;
                    f.at = at;
                    let id = f.reader.links.len();
                    f.reader.links.push(dest_url.to_string());
                    f.push(424., Block::Image(id));
                    f.gap = 9.;
                }
                Tag::Table(_) => {
                    f.end(8.);
                    table = true
                }
                _ => (),
            },
            Event::End(k) => match k {
                TagEnd::Heading(_) => {
                    f.end(9.);
                    f.size = base;
                    f.style.bold = false;
                    heading = false;
                    f.reader.headings.push((label.clone(), head_at));
                }
                TagEnd::Paragraph => f.end(if f.lists.is_empty() { 13. } else { 4. }),
                TagEnd::BlockQuote(_) => {
                    f.end(14.);
                    f.quote = f.quote.saturating_sub(1);
                    f.x = f.margin()
                }
                TagEnd::CodeBlock => {
                    f.end(13.);
                    f.code = false;
                    f.size = base;
                }
                TagEnd::Item => f.end(5.),
                TagEnd::List(_) => {
                    f.end(10.);
                    f.lists.pop();
                    f.x = f.margin()
                }
                TagEnd::Link => f.style.link = None,
                TagEnd::Strong => f.style.bold = heading,
                TagEnd::Emphasis => f.style.italic = false,
                TagEnd::Strikethrough => f.style.strike = false,
                _ => (),
            },
            Event::TaskListMarker(done) => {
                f.runs.clear();
                f.at = at;
                f.task = Some((at, done));
            }
            Event::Text(t) => {
                if heading {
                    label.push_str(&t)
                }
                f.text(&t, at)
            }
            Event::Code(t) => {
                if heading {
                    label.push_str(&t)
                }
                f.style.code = true;
                f.text(&t, at);
                f.style.code = false
            }
            Event::HardBreak => f.end(0.),
            Event::SoftBreak => f.end(1.),
            Event::Rule => {
                f.end(6.);
                f.at = at;
                f.push(14., Block::Rule);
                f.gap = 8.;
            }
            Event::Html(t) | Event::InlineHtml(t) if t.starts_with("<br") => f.end(0.),
            _ => (),
        }
    }
    f.end(0.);
    f.reader
}

fn embed(g: &mut Board, from: &str, target: &str, y: f32, h: f32) -> R<()> {
    let (rel, _) = vault::resolve(from, target)?;
    let path = vault::path(&rel)?;
    if fs::metadata(&path)?.len() > CAP {
        return Err("Image over 16 MiB".into());
    }
    if rel.to_lowercase().ends_with(".svg") {
        let b = store::read_ink(&path)?;
        let z = (h - 4.) / 992.;
        let dx = 372. - 372. * z;
        g.fill(a(dx, y, 744. * z, h), 255);
        b.page().paint(g, View { z, dx, dy: y + 2. });
        g.round(a(dx, y, 744. * z, h), 2., 195, 0.7);
        return Ok(());
    }
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(40 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode()?.into_rgba8();
    let (w, ht) = img.dimensions();
    let mut pixels = img.into_raw();
    for px in pixels.chunks_exact_mut(4) {
        if px[3] < 255 {
            let alpha = u16::from(px[3]);
            for v in &mut px[..3] {
                *v = ((*v as u16 * alpha + 127) / 255) as u8;
            }
        }
    }
    let pix = tiny_skia::Pixmap::from_vec(
        pixels,
        tiny_skia::IntSize::from_wh(w, ht).ok_or("Empty image")?,
    )
    .ok_or("Bad dimensions")?;
    let scale = ((RIGHT - LEFT) / w as f32).min(h / ht as f32);
    let (xw, xh) = (w as f32 * scale, ht as f32 * scale);
    Board::blit(
        &mut g.pix,
        &pix,
        a(372. - xw / 2., y + (h - xh) / 2., xw, xh),
    );
    Ok(())
}
fn src_head(t: &str, at: usize) -> usize {
    let at = t.floor_char_boundary(at.min(t.len()));
    t[..at].rfind('\n').map_or(0, |n| n + 1)
}
impl App {
    pub fn open_markdown(&mut self, name: &str, pos: usize, anchor: &str) -> R<()> {
        let path = vault::path(name)?;
        if fs::metadata(&path)?.len() > LIMIT as u64 {
            return Err("Markdown limit is 256 KB".into());
        }
        let src = fs::read_to_string(path)?;
        let mut reader = layout(&self.board, &src, self.vault.level);
        let mut at = pos.min(src.len());
        if !anchor.is_empty() {
            let norm = |s: &str| s.to_lowercase().replace(' ', "-");
            at = reader
                .headings
                .iter()
                .find(|h| norm(&h.0) == norm(anchor))
                .ok_or("Heading not found")?
                .1;
        }
        reader.page = reader.locate(at);
        self.entry = Entry {
            mode: "md".into(),
            title: name.into(),
            original: hash(src.as_bytes()),
            cursor: src.floor_char_boundary(at),
            text: src,
            ..Default::default()
        };
        self.vault.editor = Default::default();
        if pos == 0 && anchor.is_empty() {
            self.entry.cursor = src_head(&self.entry.text, reader.start())
        }
        self.vault.reader = reader;
        self.show("reader");
        Ok(())
    }
    pub fn read_current(&mut self, preview: bool, at: usize) {
        let mut reader = layout(&self.board, &self.entry.text, self.vault.level);
        reader.preview = preview;
        reader.page = reader.locate(at);
        self.vault.reader = reader;
        self.show("reader");
    }
    pub fn return_to_vault(&mut self) {
        self.entry = Default::default();
        self.vault.reader = Default::default();
        self.vault.editor = Default::default();
        self.show("vault");
        self.offset = self
            .vault
            .scroll
            .min((self.vault.folders.len() + self.files.len()) / ui::LIMIT * ui::LIMIT);
    }
    fn follow_md(&mut self, n: usize) -> R<()> {
        let href = self.vault.reader.links.get(n).ok_or("No link")?;
        let (target, anchor) = vault::resolve(&self.entry.title, href)?;
        let lower = target.to_ascii_lowercase();
        if lower.ends_with(".pdf") {
            let page = anchor
                .strip_prefix("page=")
                .and_then(|v| v.parse::<usize>().ok())
                .and_then(|n| n.checked_sub(1));
            self.import(&vault::path(&target)?)?;
            if let Some(i) = page {
                self.go(self.idx, i, false)?
            }
            return Ok(());
        }
        if !lower.ends_with(".md") {
            return Err("Only Markdown and PDF links open here".into());
        }
        let prev = (self.entry.title.clone(), self.vault.reader.start());
        self.open_markdown(&target, 0, &anchor)?;
        if self.vault.trail.len() >= 40 {
            self.vault.trail.remove(0);
        }
        self.vault.trail.push(prev);
        Ok(())
    }
    // Old releases sent SVG previews without native notebooks. Recover only
    // explicitly requested ink, under a fresh ID, never by guessing a title.
    fn open_ink(&mut self, copy: bool) -> R<()> {
        let file = &self.entry.title;
        let (title, id) = layout::index_title(self.layout.wire(file)).ok_or("No notebook")?;
        if trash::blocked(&trash::book_key(id))? {
            return Err("Restore this notebook from Trash first".into());
        }
        if let Some(i) = self.books.iter().position(|b| b.id == id) {
            return self.go(i, self.books[i].pos, true);
        }
        if !copy || root().join("books").join(format!("{id}.json")).exists() {
            return Err("Sync again to open the notebook".into());
        }
        let mut book = Book::new("Imported", &format!("{title} · Ink copy"));
        let mut bytes = 0u64;
        let mut found = false;
        for href in &self.vault.reader.links {
            if !href.to_ascii_lowercase().ends_with(".svg") {
                continue;
            }
            let (rel, _) = vault::resolve(file, href)?;
            let Some((owner, n, "svg")) = layout::ink(self.layout.wire(&rel)) else {
                continue;
            };
            if owner != id {
                continue;
            }
            let page = n.parse::<usize>()?;
            if !(1..=20000).contains(&page) {
                return Err("Invalid ink page number".into());
            }
            let path = vault::path(&rel)?;
            bytes += fs::metadata(&path)?.len();
            if bytes > CAP {
                return Err("Ink copy too large · sync the original".into());
            }
            let ink = store::read_ink(&path)?;
            if ink.page().visible().next().is_none() {
                return Err("Missing stroke data".into());
            }
            if book.pages.len() < page {
                book.pages.resize_with(page, Page::default)
            }
            book.pages[page - 1] = ink.pages.into_iter().next().ok_or("Missing page")?;
            found = true;
        }
        if !found {
            return Err("No recoverable Folio strokes".into());
        }
        self.add_book(book)?;
        self.say("Editable ink copy created");
        Ok(())
    }
    pub fn reader_action(&mut self, cmd: &str) -> R<()> {
        if cmd == "noop"
            && self.msg.is_empty()
            && self.vault.reader.expanded.is_none()
            && !self.vault.reader.contents
        {
            return Ok(());
        }
        self.dirty = true;
        self.msg.clear();
        let (key, value) = cmd.split_once(':').unwrap_or((cmd, "0"));
        let r = &mut self.vault.reader;
        let preview = r.preview;
        if r.expanded.take().is_some() {
            return Ok(());
        }
        if r.contents {
            match key {
                "moreRows" if self.offset + 14 < r.headings.len() => self.offset += 14,
                "lessRows" => self.offset = self.offset.saturating_sub(14),
                "section" => {
                    if let Some(h) = r.headings.get(value.parse::<usize>()?) {
                        r.page = r.locate(h.1)
                    }
                    r.contents = false;
                }
                _ => r.contents = false,
            }
            return Ok(());
        }
        match key {
            "openInk" | "copyInk" if !preview => return self.open_ink(key == "copyInk"),
            "expandImage" => r.expanded = Some(value.parse()?),
            "toFolder" => {
                self.vault.trail.clear();
                self.vault.dir = vault::parent(&self.entry.title).to_string();
                self.vault.filter.clear();
                self.vault.scroll = 0;
                self.return_to_vault();
            }
            "close" if preview => self.show("edit"),
            "close" => {
                if let Some((target, at)) = self.vault.trail.pop() {
                    if let Err(e) = self.open_markdown(&target, at, "") {
                        self.return_to_vault();
                        return Err(e);
                    }
                } else {
                    self.return_to_vault()
                }
            }
            "moreRows" => r.page = (r.page + 1).min(r.pages.len() - 1),
            "lessRows" => r.page = r.page.saturating_sub(1),
            "checkTask" | "mdAt" if !preview && self.layout.known(&self.entry.title) => {
                self.say("Notebook preview · Choose Edit copy for Markdown")
            }
            "mdAt" if !preview => {
                let at = value.parse::<usize>()?.min(self.entry.text.len());
                self.entry.cursor = self.entry.text.floor_char_boundary(at);
                self.entry.mark = None;
                self.show("edit")
            }
            "mdEdit" => {
                if !preview && r.locate(self.entry.cursor) != r.page {
                    self.entry.cursor = self
                        .entry
                        .text
                        .floor_char_boundary(r.start().min(self.entry.text.len()));
                }
                if !preview && self.layout.known(&self.entry.title) {
                    // Generated indexes belong to the exporter. A sibling keeps
                    // the relative ink/PDF links valid without blocking refreshes.
                    let dir = vault::parent(&self.entry.title);
                    let base = vault::title(&self.entry.title);
                    let bin = trash::load()?;
                    let mut available = None;
                    for n in 1..=100 {
                        let suffix = if n == 1 {
                            String::new()
                        } else {
                            format!(" {n}")
                        };
                        let name = format!("{dir}/{base} notes{suffix}.md");
                        if !vault::path(&name)?.try_exists()?
                            && !bin.blocked(&trash::identity(&name))
                        {
                            available = Some(name);
                            break;
                        }
                    }
                    self.entry.title = available.ok_or("No free copy name")?;
                    self.entry.original.clear();
                }
                self.show("edit");
            }
            "mdSave" if preview => self.md_save_reader()?,
            "readPlus" | "readMinus" => {
                let at = r.start();
                self.vault.level =
                    (self.vault.level + if key == "readPlus" { 1 } else { -1 }).clamp(-2, 3);
                self.read_current(preview, at);
            }
            "outline" => {
                self.offset = 0;
                r.contents = true
            }
            "mdLink" if !preview => self.follow_md(value.parse()?)?,
            "checkTask" if !preview => {
                let at: usize = value.parse()?;
                let old = self
                    .entry
                    .text
                    .as_bytes()
                    .get(at..at + 3)
                    .ok_or("Task changed")?;
                if !matches!(old, b"[ ]" | b"[x]" | b"[X]") {
                    return Err("Invalid task marker".into());
                }
                let off = old[1] == b' ';
                let undo = self.entry.text.clone();
                self.entry
                    .text
                    .replace_range(at + 1..at + 2, if off { "x" } else { " " });
                self.entry.cursor = at;
                if let Err(e) = self.md_save_reader() {
                    self.entry.text = undo;
                    return Err(e);
                }
            }
            _ => (),
        }
        Ok(())
    }
    pub fn render_markdown(&mut self) {
        let r = &self.vault.reader;
        let g = &mut self.board;
        let file = &self.entry.title;
        if let Some(id) = r.expanded {
            g.hit(a(0., 0., 744., 992.), "close");
            if r.links
                .get(id)
                .is_none_or(|href| embed(g, file, href, 7., 978.).is_err())
            {
                g.center("Preview unavailable", 372., 489., 20., BOLD, BLACK)
            }
            g.round(a(13., 15., 49., 49.), 12., BG, 0.);
            g.button("x", 37., 40., 22., BLACK, "close");
            return;
        }
        g.button("arrow-left", 37., 40., 25., BLACK, "close");
        let folder = if r.preview {
            "Unsaved preview"
        } else if !vault::parent(file).is_empty() {
            vault::parent(file)
        } else {
            "Obsidian vault"
        };
        g.text(&g.fit(folder, 390., 14., FONT), 74., 29., 14., FONT, 86);
        g.text(
            &g.fit(vault::title(file), 397., 21., BOLD),
            74.,
            56.,
            21.,
            BOLD,
            BLACK,
        );
        g.fill(a(0., 78., 744., 1.), 170);
        if r.contents {
            g.center("Close", 665., 46., 18., BOLD, BLACK);
            g.hit(a(600., 9., 135., 60.), "close");
            g.text("Contents", LEFT, 133., 26., BOLD, BLACK);
            for (i, (title, at)) in r.headings.iter().enumerate().skip(self.offset).take(14) {
                let y = 174. + (i - self.offset) as f32 * 51.;
                g.text(
                    &g.fit(title, 574., 19., FONT),
                    LEFT,
                    y + 7.,
                    19.,
                    FONT,
                    BLACK,
                );
                g.center(
                    &(r.locate(*at) + 1).to_string(),
                    662.,
                    y + 7.,
                    17.,
                    FONT,
                    70,
                );
                g.fill(a(LEFT, y + 24., RIGHT - LEFT, 0.6), 195);
                g.hit(a(32., y - 25., 680., 50.), format!("section:{i}"));
            }
            nav(g, self.offset / 14, r.headings.len().div_ceil(14));
            return;
        }
        if r.preview {
            g.center("Edit", 554., 46., 17., BOLD, BLACK);
            g.hit(a(500., 8., 100., 64.), "mdEdit");
        } else {
            g.center(
                "A−",
                514.,
                47.,
                20.,
                BOLD,
                if self.vault.level <= -2 { 155 } else { BLACK },
            );
            g.hit(a(485., 9., 55., 62.), "readMinus");
            g.center(
                "A+",
                569.,
                47.,
                20.,
                BOLD,
                if self.vault.level >= 3 { 155 } else { BLACK },
            );
            g.hit(a(541., 9., 55., 62.), "readPlus");
        }
        g.round(
            a(608., 17., 110., 45.),
            11.,
            BLACK,
            if r.preview { 0. } else { 1.2 },
        );
        if r.preview {
            g.center("Save", 663., 46., 17., BOLD, 255);
        } else if self.layout.known(file) {
            g.center("Edit copy", 663., 46., 16., BOLD, BLACK)
        } else {
            g.icon("pencil", 637., 40., 19., BLACK);
            g.center("Edit", 677., 46., 17., BOLD, BLACK);
        }
        g.hit(
            a(603., 9., 119., 62.),
            if r.preview { "mdSave" } else { "mdEdit" },
        );
        if r.pages[r.page].is_empty() {
            g.icon("file-pen-line", 372., 414., 39., 73);
            g.center("Tap Edit to start writing", 372., 464., 21., FONT, 63);
            g.hit(a(175., 357., 394., 158.), "mdEdit")
        }
        for row in &r.pages[r.page] {
            let (y, h) = (row.y, row.h);
            match &row.block {
                Block::Rule => g.fill(a(LEFT, y + 6., RIGHT - LEFT, 1.), 136),
                Block::Image(i) => {
                    let target = &r.links[*i];
                    if embed(g, file, target, y, h).is_err() {
                        g.round(a(LEFT, y, RIGHT - LEFT, h), 10., 169, 1.);
                        g.icon("image", 372., y + h / 2. - 30., 30., 83);
                        g.center("Preview unavailable", 372., y + h / 2. + 17., 17., BOLD, 70);
                        g.center(
                            &g.fit(target, 600., 15., FONT),
                            372.,
                            y + h / 2. + 48.,
                            15.,
                            FONT,
                            82,
                        );
                    } else {
                        g.hit(a(LEFT, y, RIGHT - LEFT, h), format!("expandImage:{i}"));
                        g.icon("expand", RIGHT - 14., y + 19., 20., 68);
                    }
                }
                Block::Table(cells, heading) => {
                    let w = (RIGHT - LEFT) / cells.len() as f32;
                    for (col, cell) in cells.iter().enumerate() {
                        let x = LEFT + w * col as f32;
                        if *heading {
                            g.fill(a(x, y, w, h), 232)
                        }
                        g.fill(a(x, y, w, 0.65), 155);
                        g.fill(a(x, y, 0.65, h), 155);
                        g.fill(a(x, y + h, w, 0.65), 155);
                        g.text(cell, x + 9., y + 20., 16., usize::from(*heading), BLACK);
                    }
                    g.fill(a(RIGHT, y, 0.65, h), 155);
                }
                Block::Text {
                    runs,
                    size,
                    quote,
                    code,
                    task,
                } => {
                    if !r.preview {
                        g.hit(a(LEFT, y, RIGHT - LEFT, h), format!("mdAt:{}", row.at));
                    }
                    let s = *size;
                    let baseline = y + s + 2.;
                    if *code {
                        g.fill(a(LEFT - 8., y, RIGHT - LEFT + 16., h + 0.5), 237)
                    }
                    if *quote {
                        g.fill(a(LEFT, y, 3., h + 0.5), 69)
                    }
                    let done = task.is_some_and(|t| t.1);
                    if let Some((at, _)) = task {
                        let x = runs.first().map_or(LEFT + 32., |r| r.x) - 32.;
                        g.round(
                            a(x, y + 5., 20., 20.),
                            4.,
                            BLACK,
                            if done { 0. } else { 1.6 },
                        );
                        if done {
                            g.icon("check", x + 10., y + 15., 17., 255)
                        }
                        if !r.preview {
                            g.hit(a(x - 15., y - 3., 48., h + 6.), format!("checkTask:{at}"));
                        }
                    }
                    for run in runs {
                        let st = run.style;
                        let face = usize::from(st.bold) + if st.italic { ITALIC } else { 0 };
                        let x = run.x;
                        if st.code {
                            g.fill(
                                a(x - 2., y + 1., g.width(&run.text, s, face) + 4., s + 6.),
                                229,
                            )
                        }
                        let end = g.text(
                            &run.text,
                            x,
                            baseline,
                            s,
                            face,
                            if done { 93 } else { BLACK },
                        );
                        if st.strike || done {
                            g.line(x, baseline - s * 0.32, end, baseline - s * 0.32, 1.3, 70)
                        }
                        if let Some(n) = st.link {
                            g.line(x, baseline + 3., end, baseline + 3., 1.2, BLACK);
                            if !r.preview {
                                g.hit(a(x - 2., y, end - x + 4., h), format!("mdLink:{n}"));
                            }
                        }
                    }
                }
            }
        }
        nav(g, r.page, r.pages.len());
        if !r.headings.is_empty() {
            g.icon("list", 46., 949., 22., BLACK);
            g.text("Contents", 68., 955., 16., BOLD, BLACK);
            g.hit(a(13., 920., 157., 58.), "outline");
        }
        if !r.preview {
            if let Some((_, id)) = layout::index_title(self.layout.wire(file)) {
                let native = self.books.iter().any(|b| b.id == id);
                let legacy = !native
                    && r.links.iter().any(|l| l.ends_with(".svg"))
                    && !r
                        .links
                        .iter()
                        .any(|l| l.ends_with(".png") || l.contains("Original.pdf"));
                if native || legacy {
                    g.round(a(526., 928., 130., 42.), 10., 105, 1.);
                    g.center(
                        if native { "Open notebook" } else { "Copy ink" },
                        591.,
                        954.,
                        15.,
                        BOLD,
                        BLACK,
                    );
                    g.hit(
                        a(520., 918., 145., 62.),
                        if native { "openInk" } else { "copyInk" },
                    );
                }
            }
            g.icon("folder", 708., 948., 21., BLACK);
            g.hit(a(673., 917., 64., 63.), "toFolder");
        }
    }
}
fn nav(g: &mut Board, page: usize, total: usize) {
    g.fill(a(0., 907., 744., 1.), 168);
    g.center(
        &format!("{} / {total}", page + 1),
        372.,
        956.,
        17.,
        BOLD,
        BLACK,
    );
    for (x, icon, cmd, enabled) in [
        (269., "chevron-left", "lessRows", page > 0),
        (475., "chevron-right", "moreRows", page + 1 < total),
    ] {
        g.icon(icon, x, 949., 25., if enabled { BLACK } else { 176 });
        if enabled {
            g.hit(a(x - 45., 914., 90., 70.), cmd)
        }
    }
}
