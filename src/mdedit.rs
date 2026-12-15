// An editor session owns the user's exact UTF-8 source. The display rows are
// byte ranges, never used to rebuild the saved document.
use super::*;
use std::ops::Range;
const TOP: f32 = 90.;
const LINE: f32 = 30.;
const ROWS: usize = 14;
const FONT_SIZE: f32 = 19.;
const LEFT: f32 = 35.;
const LIMIT: usize = 256_000;
struct Change {
    start: usize,
    before: String,
    after: String,
    cursor: usize,
    next: usize,
}
#[derive(Default, PartialEq)]
struct Line {
    label: String,
    caret: Option<usize>,
    selected: Range<usize>,
}
#[derive(Default)]
pub struct Editor {
    undo: Vec<Change>,
    redo: Vec<Change>,
    lines: Vec<Range<usize>>,
    last: Vec<Line>,
    anchor: Option<usize>,
    symbols: bool,
    confirm: bool,
}
pub fn key(k: u32, m: u32) -> Option<&'static str> {
    if m & 1 != 0 {
        return match k {
            44 if m & 2 != 0 => Some("mdRedo"),
            44 => Some("mdUndo"),
            31 | 28 => Some("done"),
            48 => Some("mdBold"),
            23 => Some("mdItalic"),
            30 => Some("mdAll"),
            105 => Some("mdStart"),
            106 => Some("mdEnd"),
            103 => Some("home"),
            108 => Some("end"),
            _ => None,
        };
    }
    match k {
        103 => Some("mdUp"),
        108 => Some("mdDown"),
        104 => Some("lessRows"),
        109 => Some("moreRows"),
        111 => Some("forwardDel"),
        15 => Some("char:    "),
        41 => Some(if m & 2 != 0 { "char:~" } else { "char:`" }),
        43 => Some(if m & 2 != 0 { "char:|" } else { "char:\\" }),
        _ => None,
    }
}
fn line_start(s: &str, at: usize) -> usize {
    s[..at].rfind('\n').map_or(0, |p| p + 1)
}
fn line_end(s: &str, at: usize) -> usize {
    let end = at + s[at..].find('\n').unwrap_or(s.len() - at);
    if end > 0 && s.as_bytes()[end - 1] == b'\r' {
        end - 1
    } else {
        end
    }
}
// Wrap a small source window around the cursor. Soft wraps are display-only.
fn rows(g: &Board, e: &Entry) -> (Vec<Range<usize>>, usize) {
    let start = e.text.ceil_char_boundary(e.cursor.saturating_sub(3500));
    let start = if start == 0 {
        0
    } else {
        e.text[start..e.cursor]
            .find('\n')
            .map_or(start, |i| start + i + 1)
    };
    let end = e
        .text
        .floor_char_boundary((e.cursor + 2400).min(e.text.len()));
    let mut out = vec![];
    let mut p = start;
    for para in e.text[start..end].split('\n') {
        let mut begin = p;
        let mut width = 0.;
        let s = para.strip_suffix('\r').unwrap_or(para);
        for word in s.split_inclusive(' ') {
            if width > 0. && width + g.width(word, FONT_SIZE, FONT) > 673. {
                out.push(begin..p);
                begin = p;
                width = 0.;
            }
            for c in word.chars() {
                let w = g.width(c.encode_utf8(&mut [0; 4]), FONT_SIZE, FONT);
                if width + w > 673. {
                    out.push(begin..p);
                    begin = p;
                    width = 0.;
                }
                width += w;
                p += c.len_utf8();
            }
        }
        out.push(begin..p);
        p += 1 + (para.len() - s.len());
    }
    let cur = out
        .partition_point(|r| r.start <= e.cursor)
        .saturating_sub(1);
    (out, cur)
}
fn place(g: &Board, s: &str, x: f32) -> usize {
    let mut pos = LEFT;
    for (i, c) in s.char_indices() {
        let w = g.width(c.encode_utf8(&mut [0; 4]), FONT_SIZE, FONT);
        if pos + w / 2. > x {
            return i;
        }
        pos += w;
    }
    s.len()
}
fn draw(g: &mut Board, i: usize, line: &Line) {
    let y = TOP + LINE * i as f32;
    let x = |s: &str| LEFT + g.width(s, FONT_SIZE, FONT);
    let caret = line.caret.map(|at| x(&line.label[..at]));
    if !line.selected.is_empty() {
        let a1 = x(&line.label[..line.selected.start]);
        let a2 = x(&line.label[..line.selected.end]);
        g.fill(a(a1, y + 1., a2 - a1, 27.), 201);
    }
    g.text(&line.label, LEFT, y + 21., FONT_SIZE, FONT, BLACK);
    if let Some(x) = caret {
        g.fill(a(x, y + 1., 1.6, 25.), BLACK)
    }
}
fn prefix(line: &str) -> (&str, &str) {
    let rest = line.trim_start_matches([' ', '\t']);
    for p in [
        "- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] ", "- ", "+ ", "* ", "> ", "###### ",
        "##### ", "#### ", "### ", "## ", "# ",
    ] {
        if rest.starts_with(p) {
            return (&line[..line.len() - rest.len()], p);
        }
    }
    let n = rest.bytes().take_while(u8::is_ascii_digit).count();
    (
        &line[..line.len() - rest.len()],
        if (1..=9).contains(&n) && rest[n..].starts_with(". ") {
            &rest[..n + 2]
        } else {
            ""
        },
    )
}
impl App {
    fn selection(&self) -> Range<usize> {
        let a = self.entry.cursor;
        let b = self.vault.editor.anchor.unwrap_or(a);
        a.min(b)..a.max(b)
    }
    fn md_replace(&mut self, r: Range<usize>, value: &str, next: usize) -> R<()> {
        let e = &mut self.entry;
        if e.text.len() - r.len() + value.len() > LIMIT {
            return Err("Markdown limit is 256 KB".into());
        }
        let ed = &mut self.vault.editor;
        let change = Change {
            start: r.start,
            before: e.text[r.clone()].into(),
            after: value.into(),
            cursor: e.cursor,
            next,
        };
        e.text.replace_range(r, value);
        e.cursor = next;
        e.shift = false;
        ed.anchor = None;
        ed.redo.clear();
        ed.undo.push(change);
        while ed.undo.len() > 128
            || ed
                .undo
                .iter()
                .map(|c| c.before.len() + c.after.len())
                .sum::<usize>()
                > 1024 * 1024
        {
            ed.undo.remove(0);
        }
        self.dirty = true;
        Ok(())
    }
    pub fn md_paste(&mut self, t: &str) -> R<()> {
        if self.vault.editor.confirm {
            return Ok(());
        }
        let r = self.selection();
        self.md_replace(r.clone(), t, r.start + t.len())
    }
    fn md_inline(&mut self, left: &str, right: &str) -> R<()> {
        let mut r = self.selection();
        let s = &self.entry.text;
        if r.is_empty() && s[..r.start].ends_with(left) && s[r.end..].starts_with(right) {
            return self.md_replace(
                r.start - left.len()..r.end + right.len(),
                "",
                r.start - left.len(),
            );
        }
        if r.is_empty() && s[r.end..].starts_with(right) {
            self.entry.cursor += right.len();
            return Ok(());
        }
        let t = &s[r.clone()];
        let (new, next) =
            if !r.is_empty() && s[..r.start].ends_with(left) && s[r.end..].starts_with(right) {
                let value = t.to_owned();
                r.start -= left.len();
                r.end += right.len();
                let next = r.start + value.len();
                (value, next)
            } else {
                (
                    format!("{left}{t}{right}"),
                    r.end + left.len() + if r.is_empty() { 0 } else { right.len() },
                )
            };
        self.md_replace(r, &new, next)
    }
    fn md_prefix(&mut self, marker: &str) -> R<()> {
        let at = self.entry.cursor;
        let start = line_start(&self.entry.text, at);
        let (indent, old) = prefix(&self.entry.text[start..]);
        let marker = match (marker, old) {
            ("# ", "# ") => "## ",
            ("# ", "## ") => "### ",
            ("# ", "### ") => "",
            ("- [ ] ", "- [x] " | "- [X] ") => "",
            (p, old) if p == old => "",
            _ => marker,
        };
        let begin = start + indent.len();
        let end = begin + old.len();
        self.md_replace(
            begin..end,
            marker,
            begin + marker.len() + at.saturating_sub(end),
        )
    }
    fn md_return(&mut self) -> R<()> {
        let e = &self.entry;
        let start = line_start(&e.text, e.cursor);
        let end = line_end(&e.text, e.cursor);
        let newline = if e.text.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        if !self.selection().is_empty() {
            return self.md_paste(newline);
        }
        let (indent, marker) = prefix(&e.text[start..end]);
        if e.cursor < start + indent.len() + marker.len() || marker.starts_with('#') {
            return self.md_paste(newline);
        }
        if !marker.is_empty()
            && e.text[start + indent.len() + marker.len()..end]
                .trim()
                .is_empty()
        {
            return self.md_replace(start..end, "", start);
        }
        let next = if marker.contains('[') {
            "- [ ] ".to_string()
        } else if let Some(num) = marker.strip_suffix(". ") {
            format!("{}. ", num.parse::<u64>()? + 1)
        } else {
            marker.to_owned()
        };
        self.md_paste(&format!("{newline}{indent}{next}"))
    }
    pub fn md_point(&mut self, p: (f32, f32), q: (f32, f32)) {
        if self.vault.editor.lines.is_empty() {
            return;
        }
        let pos = |(x, y): (f32, f32)| {
            let i = ((y - TOP) / LINE).max(0.) as usize;
            let lines = &self.vault.editor.lines;
            let r = &lines[i.min(lines.len() - 1)];
            if i >= lines.len() {
                r.end
            } else {
                r.start + place(&self.board, &self.entry.text[r.clone()], x)
            }
        };
        let at = pos(p);
        let end = pos(q);
        self.entry.cursor = end;
        self.vault.editor.anchor = (at != end && (p.0 - q.0).hypot(p.1 - q.1) > 8.).then_some(at);
        self.dirty = true
    }
    fn md_move(&mut self, dy: isize) {
        let e = &mut self.entry;
        let (lines, cur) = rows(&self.board, e);
        let col = self
            .board
            .width(&e.text[lines[cur].start..e.cursor], FONT_SIZE, FONT);
        let r = &lines[cur.saturating_add_signed(dy).min(lines.len() - 1)];
        e.cursor = r.start + place(&self.board, &e.text[r.clone()], LEFT + col);
    }
    pub fn md_action(&mut self, cmd: &str) -> R<()> {
        self.dirty = true;
        self.msg.clear();
        if self.vault.editor.confirm {
            match cmd {
                "discard" => {
                    if self.entry.original.is_empty() {
                        self.return_to_vault()
                    } else {
                        let file = self.entry.title.clone();
                        let at = self.vault.reader.start();
                        self.return_to_vault();
                        self.open_markdown(&file, at, "")?
                    }
                }
                "close" | "keep" => self.vault.editor.confirm = false,
                "done" => self.md_save_reader()?,
                _ => (),
            }
            return Ok(());
        }
        let r = self.selection();
        let e = &mut self.entry;
        if matches!(
            cmd,
            "left"
                | "right"
                | "home"
                | "end"
                | "mdStart"
                | "mdEnd"
                | "mdUp"
                | "mdDown"
                | "lessRows"
                | "moreRows"
        ) {
            self.vault.editor.anchor = None;
        }
        match cmd {
            "close" => {
                if e.original != hash(e.text.as_bytes()) {
                    self.vault.editor.confirm = true;
                    e.frame = None
                } else {
                    self.read_current(false, self.entry.cursor)
                }
            }
            "done" => self.md_save_reader()?,
            "preview" => self.read_current(true, self.entry.cursor),
            "left" | "right" => {
                if cmd == "left" {
                    e.cursor = if !r.is_empty() { r.start } else { e.left() };
                    if e.text[e.cursor..].starts_with("\n") && e.text[..e.cursor].ends_with('\r') {
                        e.cursor -= 1
                    }
                } else {
                    e.cursor = if !r.is_empty() { r.end } else { e.right() };
                    if e.text[..e.cursor].ends_with('\r') && e.text[e.cursor..].starts_with('\n') {
                        e.cursor += 1
                    }
                }
            }
            "home" => e.cursor = 0,
            "end" => e.cursor = e.text.len(),
            "mdStart" => e.cursor = line_start(&e.text, e.cursor),
            "mdEnd" => e.cursor = line_end(&e.text, e.cursor),
            "mdUp" => self.md_move(-1),
            "mdDown" => self.md_move(1),
            "lessRows" => self.md_move(-12),
            "moreRows" => self.md_move(12),
            "shift" => e.shift = !e.shift,
            "symbols" => {
                self.vault.editor.symbols = !self.vault.editor.symbols;
                e.shift = false;
                e.frame = None;
            }
            "mdAll" => {
                self.vault.editor.anchor = Some(0);
                e.cursor = e.text.len()
            }
            "mdUndo" | "mdRedo" => {
                let ed = &mut self.vault.editor;
                ed.anchor = None;
                if cmd == "mdUndo" {
                    if let Some(c) = ed.undo.pop() {
                        e.text
                            .replace_range(c.start..c.start + c.after.len(), &c.before);
                        e.cursor = c.cursor;
                        ed.redo.push(c)
                    }
                } else if let Some(c) = ed.redo.pop() {
                    e.text
                        .replace_range(c.start..c.start + c.before.len(), &c.after);
                    e.cursor = c.next;
                    ed.undo.push(c)
                }
            }
            "del" | "forwardDel" => {
                let mut cut = r;
                if cut.is_empty() {
                    if cmd == "del" {
                        cut.start = e.left();
                        if &e.text[cut.clone()] == "\n" && e.text[..cut.start].ends_with('\r') {
                            cut.start -= 1
                        }
                    } else {
                        cut.end = e.right();
                        if &e.text[cut.clone()] == "\r" && e.text[cut.end..].starts_with('\n') {
                            cut.end += 1
                        }
                    }
                }
                if !cut.is_empty() {
                    let next = cut.start;
                    self.md_replace(cut, "", next)?
                }
            }
            "mdBold" => self.md_inline("**", "**")?,
            "mdItalic" => self.md_inline("*", "*")?,
            "mdCode" => self.md_inline("`", "`")?,
            "mdWiki" => self.md_inline("[[", "]]")?,
            "mdHeading" => self.md_prefix("# ")?,
            "mdList" => self.md_prefix("- ")?,
            "mdQuote" => self.md_prefix("> ")?,
            "mdOrdered" => self.md_prefix("1. ")?,
            "mdTask" => self.md_prefix("- [ ] ")?,
            "return" => self.md_return()?,
            "space" => self.md_paste(" ")?,
            c if c.starts_with("char:") => self.md_paste(&c[5..])?,
            _ => (),
        }
        Ok(())
    }
    // Recheck the actual bytes under the same lock as WebDAV and Trash.
    // Save a separate file if Obsidian changed, moved or removed the note.
    fn write_markdown(&mut self) -> R<bool> {
        let _guard = file_lock(".folio-edit.lock")?;
        let e = &mut self.entry;
        let sum = hash(e.text.as_bytes());
        if e.original == sum {
            return Ok(false);
        }
        let dest = vault::path(&e.title)?;
        let blocked = trash::blocked(&trash::identity(self.layout.wire(&e.title)))?;
        let changed = if dest.try_exists()? {
            fs::metadata(&dest)?.len() > LIMIT as u64 || hash(&fs::read(&dest)?) != e.original
        } else {
            !e.original.is_empty()
        };
        let copy = changed || blocked;
        if copy {
            let rel = format!("Recovered/{}/{}", unique(), vault::leaf(&e.title));
            let target = vault::path(&rel)?;
            if target.try_exists()? {
                return Err("Could not save a recovery copy".into());
            }
            put(&target, e.text.as_bytes())?;
            e.title = rel;
        } else {
            put(&dest, e.text.as_bytes())?;
        }
        e.original = sum;
        self.changed = Some(Instant::now());
        if self.sync {
            self.due = Instant::now() + Duration::from_secs(3)
        }
        Ok(copy)
    }
    pub fn md_save_reader(&mut self) -> R<()> {
        let copy = self.write_markdown()?;
        self.vault.editor = Default::default();
        self.read_current(false, self.entry.cursor);
        if copy {
            self.say("Original changed · Edit saved in Recovered")
        }
        Ok(())
    }
    pub fn md_finish(&mut self) -> R<()> {
        if self.entry.mode == "md"
            && (self.menu == "edit" || self.menu == "reader" && self.vault.reader.preview)
            && !reset::interrupted()
        {
            self.write_markdown()?;
        }
        Ok(())
    }
}
impl App {
    fn md_lines(&mut self) -> Vec<Line> {
        let r = self.selection();
        let e = &self.entry;
        let ed = &mut self.vault.editor;
        let (lines, cur) = rows(&self.board, e);
        // Keep tapped lines in place, even when the viewport is scrolled.
        let previous = ed
            .lines
            .first()
            .and_then(|first| lines.binary_search_by_key(&first.start, |r| r.start).ok());
        let start = previous
            .filter(|&old| cur >= old && cur < old + ROWS)
            .unwrap_or_else(|| cur.saturating_sub(ROWS - 3))
            .min(lines.len().saturating_sub(ROWS));
        ed.lines = lines.into_iter().skip(start).take(ROWS).collect();
        ed.lines
            .iter()
            .enumerate()
            .map(|(i, range)| {
                let label = e.text[range.clone()].to_owned();
                let caret = (i + start == cur).then(|| (e.cursor - range.start).min(label.len()));
                let index = |at: usize| at.saturating_sub(range.start).min(label.len());
                let selected = if r.is_empty() {
                    0..0
                } else {
                    index(r.start)..index(r.end)
                };
                Line {
                    label,
                    caret,
                    selected,
                }
            })
            .collect()
    }
    pub fn md_partial(&mut self) -> bool {
        let Some((shift, _)) = self.entry.frame else {
            return false;
        };
        if !self.msg.is_empty() || self.vault.editor.confirm {
            return false;
        }
        let lines = self.md_lines();
        let ed = &mut self.vault.editor;
        let g = &mut self.board;
        let n = ed.last.len().max(lines.len());
        let mut top = n;
        let mut bottom = 0;
        for i in 0..n {
            if lines.get(i) != ed.last.get(i) {
                top = top.min(i);
                bottom = i + 1
            }
        }
        if bottom > 0 {
            let r = a(
                22.,
                TOP + top as f32 * LINE,
                700.,
                (bottom - top) as f32 * LINE,
            );
            g.fill(r, BG);
            for (i, line) in lines.iter().enumerate().take(bottom).skip(top) {
                draw(g, i, line)
            }
            g.publish_region(r, 2);
        }
        if shift != self.entry.shift && !ed.symbols {
            Self::letter_keys(g, self.entry.shift, true);
            g.publish_region(a(16., 670., 712., 234.), 2);
        }
        ed.last = lines;
        self.entry.frame = Some((self.entry.shift, vec![]));
        true
    }
    pub fn md_keyboard(&mut self) {
        let lines = self.md_lines();
        let e = &mut self.entry;
        let ed = &mut self.vault.editor;
        let g = &mut self.board;
        g.button("x", 36., 39., 22., BLACK, "close");
        g.text(
            &g.fit(vault::title(&e.title), 270., 21., BOLD),
            73.,
            46.,
            21.,
            BOLD,
            BLACK,
        );
        g.button("undo-2", 381., 39., 23., BLACK, "mdUndo");
        g.button("redo-2", 438., 39., 23., BLACK, "mdRedo");
        g.icon("eye", 495., 39., 21., BLACK);
        g.text("Preview", 515., 45., 17., BOLD, BLACK);
        g.hit(a(474., 8., 122., 59.), "preview");
        g.round(a(610., 15., 110., 46.), 11., BLACK, 0.);
        g.center("Save", 665., 45., 18., BOLD, 255);
        g.hit(a(604., 8., 123., 59.), "done");
        g.fill(a(0., 76., 744., 1.), 154);
        g.hit(a(16., TOP - 6., 712., 430.), "mdCaret");
        for (i, line) in lines.iter().enumerate() {
            draw(g, i, line)
        }
        ed.last = lines;
        g.fill(a(0., 520., 744., 1.), 156);
        for (i, (label, cmd)) in [
            ("H", "mdHeading"),
            ("B", "mdBold"),
            ("I", "mdItalic"),
            ("•", "mdList"),
            ("1.", "mdOrdered"),
            ("task", "mdTask"),
            ("“", "mdQuote"),
            ("<>", "mdCode"),
            ("[[ ]]", "mdWiki"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 49. + 81. * i as f32;
            match cmd {
                "mdTask" => g.icon("list-checks", x, 553., 24., BLACK),
                "mdList" => g.icon("list", x, 553., 24., BLACK),
                "mdQuote" => g.center(label, x, 571., 33., BOLD, BLACK),
                _ => g.center(
                    label,
                    x,
                    560.,
                    20.,
                    if cmd == "mdItalic" {
                        ITALIC + BOLD
                    } else {
                        BOLD
                    },
                    BLACK,
                ),
            }
            g.hit(a(x - 38., 525., 76., 56.), cmd)
        }
        g.fill(a(23., 585., 698., 0.7), 187);
        for (i, (label, cmd)) in [
            ("Start", "home"),
            ("PgUp", "lessRows"),
            ("arrow-left", "left"),
            ("Up", "mdUp"),
            ("Down", "mdDown"),
            ("arrow-right", "right"),
            ("PgDn", "moreRows"),
            ("End", "end"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 49. + 92. * i as f32;
            if label.starts_with("arrow") {
                g.icon(label, x, 616., 21., BLACK)
            } else {
                g.center(label, x, 622., 16., BOLD, BLACK)
            }
            g.hit(a(x - 45., 588., 90., 56.), cmd)
        }
        g.fill(a(0., 648., 744., 1.), 150);
        if ed.symbols {
            for (i, row) in ["#*_~`>|-+=", "[](){}<>/\\", "!?;:'\"@&%", "$^,.:+–"]
                .iter()
                .enumerate()
            {
                for (j, c) in row.chars().enumerate() {
                    let x = 372. + (j as f32 - (row.chars().count() - 1) as f32 / 2.) * 72.;
                    let y = 692. + 64. * i as f32;
                    g.round(a(x - 32., y - 27., 64., 54.), 9., 100, 1.);
                    g.center(&c.to_string(), x, y + 8., 22., FONT, BLACK);
                    g.hit(a(x - 35., y - 31., 70., 62.), format!("char:{c}"))
                }
            }
        } else {
            Self::letter_keys(g, e.shift, false)
        }
        for (x, w, label, cmd) in [
            if ed.symbols {
                (13., 99., "Tab", "char:    ")
            } else {
                (13., 99., "Shift", "shift")
            },
            (120., 84., if ed.symbols { "ABC" } else { "#+=" }, "symbols"),
            (212., 219., "Space", "space"),
            (439., 129., "Delete", "del"),
            (576., 155., "Return", "return"),
        ] {
            g.round(a(x, 922., w, 55.), 9., 80, 1.);
            g.center(label, x + w / 2., 957., 17., FONT, BLACK);
            g.hit(a(x, 918., w, 63.), cmd)
        }
        if ed.confirm {
            g.hit(a(0., 0., 744., 992.), "noop");
            let panel = a(64., 270., 616., 216.);
            g.round(panel, 18., BG, 0.);
            g.round(panel, 18., BLACK, 1.4);
            g.text("Save your changes?", 96., 327., 26., BOLD, BLACK);
            g.text(
                "Discard will remove your unsaved edits.",
                96.,
                366.,
                17.,
                FONT,
                70,
            );
            for (x, label, cmd) in [
                (176., "Discard", "discard"),
                (372., "Keep editing", "keep"),
                (568., "Save", "done"),
            ] {
                let r = a(x - 85., 402., 170., 53.);
                g.round(r, 10., BLACK, if cmd == "done" { 0. } else { 1. });
                g.center(
                    label,
                    x,
                    435.,
                    17.,
                    BOLD,
                    if cmd == "done" { 255 } else { BLACK },
                );
                g.hit(r, cmd)
            }
        }
        e.frame = (!ed.confirm && self.msg.is_empty()).then_some((e.shift, vec![]))
    }
}
