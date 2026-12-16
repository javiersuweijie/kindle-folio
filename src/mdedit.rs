// An editor session owns the user's exact UTF-8 source. The display rows are
// byte ranges, never used to rebuild the saved document.
use super::*;
use std::ops::Range;
const LIMIT: usize = 256_000;
struct Change {
    start: usize,
    before: String,
    after: String,
    cursor: usize,
    next: usize,
}
#[derive(Default)]
pub struct Editor {
    undo: Vec<Change>,
    redo: Vec<Change>,
    pub(crate) symbols: bool,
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
        e.mark = None;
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
        let r = self.entry.selection();
        self.md_replace(r.clone(), t, r.start + t.len())
    }
    fn md_inline(&mut self, left: &str, right: &str) -> R<()> {
        let mut r = self.entry.selection();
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
        if !self.entry.selection().is_empty() {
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
        let e = &mut self.entry;
        if matches!(
            cmd,
            "mdStart" | "mdEnd" | "mdUp" | "mdDown" | "lessRows" | "moreRows"
        ) {
            e.mark = None;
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
            "left" | "right" | "home" | "end" => e.navigate(cmd, false),
            "mdStart" => e.cursor = line_start(&e.text, e.cursor),
            "mdEnd" => e.cursor = line_end(&e.text, e.cursor),
            "mdUp" => self.move_row(-1),
            "mdDown" => self.move_row(1),
            "lessRows" => self.move_row(-12),
            "moreRows" => self.move_row(12),
            "shift" => e.shift = !e.shift,
            "symbols" => {
                self.vault.editor.symbols = !self.vault.editor.symbols;
                e.shift = false;
                e.frame = None;
            }
            "mdAll" => {
                e.mark = Some(0);
                e.cursor = e.text.len()
            }
            "mdUndo" | "mdRedo" => {
                let ed = &mut self.vault.editor;
                e.mark = None;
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
                let cut = e.deletion(cmd == "forwardDel");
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
        self.entry.mark = None;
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
    pub fn md_keyboard(&mut self) {
        self.draw_input();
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
        e.frame = (!ed.confirm && self.msg.is_empty()).then_some(e.shift)
    }
}
