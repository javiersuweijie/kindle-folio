use super::*;
pub const LIMIT: usize = 12;
pub const UNDO_X: f32 = 519.;
pub const REDO_X: f32 = 572.;
pub fn row_limit(menu: &str) -> usize {
    // The five shortcuts and Settings stay on screen when paging through books.
    if menu == "more" {
        14
    } else if menu == "library" {
        9
    } else {
        LIMIT
    }
}
pub const KEYS: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm,."];
pub const BAR: Area = Area {
    x: 56.,
    y: 865.,
    w: 632.,
    h: 69.,
};
// The original tools retain their command IDs. Lasso sits between Select and Hand.
pub const CENTERS: [f32; 10] = [92., 202., 268., 326., 384., 442., 500., 558., 646., 147.];
pub const ICONS: [&str; 8] = [
    "mouse-pointer-2",
    "hand",
    "pen-line",
    "highlighter",
    "eraser",
    "type",
    "shapes",
    "link-2",
];
impl App {
    pub fn chrome(&mut self) {
        let b = &self.books[self.idx];
        let count = self.links().len()
            + self.targets().len()
            + self.pdf.as_ref().map_or(0, |p| p.web.len());
        let g = &mut self.board;
        if self.focus {
            g.round(a(680., 928., 50., 50.), 14., BG, 0.);
            g.button("minimize", 705., 953., 21., 65, "focus");
            return;
        }
        g.fill(a(0., 0., 744., 74.), BG);
        g.fill(a(0., 73., 744., 0.9), 161);
        g.hit(a(0., 0., 744., 74.), "noop");
        g.button("panel-left", 38., 36.5, 24., BLACK, "library");
        let folder = g.fit(&b.folder, 90., 17., FONT);
        let end = g.text(&folder, 72., 42., 17., FONT, 61);
        g.text("/", end + 12., 42., 18., FONT, 117);
        let t = g.fit(&b.title, 398. - end, 17.3, BOLD);
        let right = g.text(&t, end + 33., 42., 17.3, BOLD, 39);
        g.hit(a(63., 7., end - 43., 58.), "library");
        g.hit(a(end + 23., 7., right - end - 17., 58.), "rename");
        g.button(
            if b.star { "starred" } else { "star" },
            right + 26.,
            36.5,
            20.,
            BLACK,
            "star",
        );
        for (x, k, cmd, off) in [
            (UNDO_X, "undo-2", "undo", self.undo.is_empty()),
            (REDO_X, "redo-2", "redo", self.redo.is_empty()),
        ] {
            g.button(k, x, 36.5, 23., if off { 174 } else { BLACK }, cmd)
        }
        g.fill(a(607., 24., 0.8, 25.), 164);
        // A static progress indicator avoids continuous redraws on E Ink.
        if self.library.sync_indicator {
            g.round(a(624., 15., 43., 43.), 12., BLACK, 0.);
            g.button("refresh-cw", 645.5, 36.5, 22., 255, "noop");
        } else {
            g.button("refresh-cw", 645.5, 36.5, 22., BLACK, "sync");
        }
        g.button("ellipsis", 707., 36.5, 23., BLACK, "more");
        let bar = BAR;
        g.round(a(bar.x, bar.y + 2., bar.w, bar.h), 19., 196, 0.);
        g.round(bar, 19., BG, 0.);
        g.round(bar, 19., 74, 1.);
        g.hit(bar.grow(3.), "noop");
        for x in [235., 601.] {
            g.fill(a(x - 0.4, 885., 0.8, 30.), 151)
        }
        for (i, x) in CENTERS.into_iter().enumerate() {
            let selected = i == self.tool;
            if selected {
                g.round(a(x - 27.5, 873., 55., 53.), 13., 20, 0.)
            }
            if i == lasso::TOOL {
                g.lasso_icon(x, 899., if selected { 255 } else { BLACK });
                if selected {
                    g.line(x - 6., 919., x + 6., 919., 1.8, 255);
                }
            } else if i < 8 {
                let c = if selected { 255 } else { BLACK };
                match (i, self.brush) {
                    (2, Brush::Pencil) => g.icon("pencil", x, 899., 26., c),
                    (2, Brush::Fountain) => {
                        // A split nib with a breather hole.
                        for sign in [-1., 1.] {
                            g.line(x, 912., x + sign * 9., 900., 1.9, c);
                            g.line(x + sign * 9., 900., x + sign * 6., 890., 1.9, c);
                        }
                        g.round(a(x - 7., 886., 14., 4.), 1., c, 1.8);
                        g.line(x, 901., x, 912., 1.6, c);
                        g.dot(x, 899., 2.3, c)
                    }
                    (2, Brush::Felt) => {
                        g.line(x - 5., 904., x + 8., 890., 9., c);
                        g.line(x - 10., 910., x - 6., 906., 4., c);
                        g.line(x - 2., 912., x + 12., 912., 3., c)
                    }
                    _ => g.icon(ICONS[i], x, 899.5, if i == 1 { 26. } else { 27. }, c),
                }
                if selected {
                    g.line(x - 6., 919., x + 6., 919., 1.8, 255)
                }
            } else {
                g.dot(x, 899.5, 12.5, self.color);
                if self.color > 220 {
                    g.round(a(x - 12.5, 887., 25., 25.), 12.5, 75, 1.)
                }
            }
            g.hit(a(x - 27.5, 869., 55., 61.), format!("tool:{i}"));
        }
        g.button("minus", 36., 965., 20., 68, "out");
        g.center(
            &format!("{:.0}%", self.view.z * 100.),
            82.,
            970.,
            15.,
            FONT,
            53,
        );
        g.hit(a(58., 943., 50., 45.), "reset");
        g.button("plus", 129., 965., 20., 68, "in");
        if !self.back.is_empty() {
            g.button("corner-up-left", 199., 965., 21., 43, "back")
        }
        if b.pages.len() > 1 {
            g.button(
                "chevron-left",
                292.,
                965.,
                22.,
                if b.pos == 0 { 170 } else { 45 },
                "prev",
            );
            g.button(
                "chevron-right",
                452.,
                965.,
                22.,
                if b.pos + 1 == b.pages.len() { 170 } else { 45 },
                "next",
            );
            g.center(
                &format!("{} / {}", b.pos + 1, b.pages.len()),
                372.,
                970.,
                15.,
                BOLD,
                48,
            );
            g.hit(a(320., 940., 104., 50.), "pages")
        }
        if b.is_pdf() {
            g.round(a(489., 948., 72., 34.), 9., 120, 0.9);
            g.center("Reset", 525., 970., 15., BOLD, BLACK);
            g.hit(a(478., 941., 89., 49.), "reset");
        }
        g.icon("link-2", 600., 965., 20., 55);
        g.text(
            &format!("{count} link{}", if count == 1 { "" } else { "s" }),
            617.,
            970.,
            15.,
            FONT,
            53,
        );
        g.hit(a(573., 941., 101., 50.), "links");
        g.fill(a(679., 955., 0.7, 20.), 166);
        g.button("maximize", 707., 965., 20., 54, "focus");
        self.rail.draw(g, b);
        if let Some(i) = self.sel {
            if let Some(o) = b.items().get(i) {
                let r = self.view.rect(o.rect);
                let x = (r.x + r.w / 2.).clamp(107., 637.);
                let y = if r.y > 142. {
                    r.y - 37.
                } else {
                    (r.y + r.h + 36.).min(825.)
                };
                g.round(a(x - 81., y - 24., 162., 48.), 12., BG, 0.);
                g.round(a(x - 81., y - 24., 162., 48.), 12., 80, 1.);
                g.button("copy", x - 51., y, 21., BLACK, "duplicate");
                g.button("trash-2", x, y, 21., BLACK, "remove");
                if matches!(o.kind.as_str(), "text" | "task" | "heading") {
                    g.button("file-pen-line", x + 51., y, 21., BLACK, "editItem")
                } else {
                    g.button("x", x + 51., y, 21., BLACK, "deselect")
                }
            }
        }
    }
    pub fn overlay(&mut self) {
        if !self.menu.is_empty() {
            self.board.hit(
                a(0., 0., 744., 992.),
                if matches!(self.menu.as_str(), "edit" | "reader") {
                    "noop"
                } else {
                    "close"
                },
            );
            match self.menu.as_str() {
                "layerUpgrade" | "layerDelete" => self.layer_confirmation(),
                "inkWait" | "inkReview" => self.transcript_modal(),
                "reader" => self.render_markdown(),
                "edit" if self.entry.mode == "md" => self.md_keyboard(),
                "edit" => self.keyboard(),
                "updates" => self.render_updates(),
                "serviceHealth" => self.render_health(),
                "connection" => self.render_connection(),
                "weight" => self.pen_menu(),
                "palette" | "shapes" => self.palette(),
                _ => self.list(),
            }
        }
        if self.library.confirm {
            self.confirm_trash()
        }
        if !self.msg.is_empty() {
            let g = &mut self.board;
            let t = g.fit(&self.msg, 630., 16., FONT);
            let w = g.width(&t, 16., FONT) + 38.;
            g.round(a(372. - w / 2., 794., w, 48.), 12., 20, 0.);
            g.center(&t, 372., 824., 16., FONT, 255);
            g.hit(a(372. - w / 2., 794., w, 48.), "dismiss")
        }
    }
    fn pen_menu(&mut self) {
        let g = &mut self.board;
        let card = a(88., 458., 360., 388.);
        g.round(a(88., 461., 360., 388.), 17., 188, 0.);
        g.round(card, 17., BG, 0.);
        g.round(card, 17., 55, 1.);
        g.hit(card, "noop");
        g.text("Pen style", 112., 497., 21., BOLD, BLACK);
        g.button("x", 419., 489., 20., BLACK, "close");
        g.fill(a(108., 516., 320., 0.8), 166);
        for (i, brush) in BRUSHES.into_iter().enumerate() {
            let y = 548. + 56. * i as f32;
            let selected = self.brush == brush;
            if selected {
                g.icon("check", 117., y, 20., BLACK)
            }
            g.text(
                brush.name(),
                139.,
                y + 6.,
                17.,
                if selected { BOLD } else { FONT },
                BLACK,
            );
            let mut o = Item::at(
                "pen",
                Area::default(),
                "",
                if brush == Brush::Felt { 3. } else { 4. },
            );
            o.brush = brush;
            let mut last = [295., y + 6., 0.25];
            for j in 1..=60 {
                let t = j as f32 / 60.;
                let angle = t * std::f32::consts::TAU;
                let pt = [
                    295. + 120. * t,
                    y + 6. - 14. * (angle * 1.4).sin() - 10. * t,
                    if brush == Brush::Fountain {
                        0.08 + 0.9 * (angle * 1.4 - 1.).sin().max(0.)
                    } else {
                        0.18 + 0.8 * t
                    },
                ];
                g.segment(View::default(), last, pt, &o, j == 1);
                last = pt;
            }
            g.hit(a(94., y - 27., 348., 54.), format!("brush:{i}"));
        }
        g.fill(a(108., 757., 320., 0.8), 166);
        g.text("Width", 112., 807., 16., BOLD, BLACK);
        for (i, width) in WEIGHTS.into_iter().enumerate() {
            let x = 216. + 62. * i as f32;
            if self.size == width {
                g.round(a(x - 24., 777., 48., 48.), 11., BLACK, 1.5)
            }
            g.line(x - 13., 809., x + 13., 793., width, BLACK);
            g.hit(a(x - 29., 768., 58., 67.), format!("weight:{i}"));
        }
    }
    fn palette(&mut self) {
        let g = &mut self.board;
        let kind = self.menu.as_str();
        let cx = match kind {
            "palette" => 533.,
            "shapes" => 490.,
            _ => 250.,
        };
        let r = a(cx - 130., 776., 260., 70.);
        g.round(r, 16., BG, 0.);
        g.round(r, 16., 68, 1.);
        g.hit(r, "noop");
        for i in 0..4 {
            let x = cx - 93. + 62. * i as f32;
            let active = match kind {
                "palette" => self.color == [20, 90, 149, 234][i],
                _ => self.shape == i,
            };
            if active {
                g.round(a(x - 24., 787., 48., 48.), 10., 25, 1.5)
            }
            match kind {
                "palette" => g.dot(x, 811., 14., [20, 90, 149, 234][i]),
                _ => {
                    if i == 3 {
                        g.line(x - 11., 820., x + 11., 802., 2., BLACK)
                    } else {
                        g.icon(
                            ["square", "circle", "arrow-up-right"][i],
                            x,
                            811.,
                            25.,
                            BLACK,
                        )
                    }
                }
            }
            g.hit(
                a(x - 29., 780., 58., 62.),
                format!("{}:{i}", if kind == "shapes" { "shape" } else { kind }),
            );
        }
    }
    fn list(&mut self) {
        let b = self.b();
        let mut rows = Vec::<(String, String, String)>::new();
        let mut row =
            |icon: &str, label: &str, cmd: &str| rows.push((icon.into(), label.into(), cmd.into()));
        let name = match self.menu.as_str() {
            "trash" => {
                let now = stamp();
                let mut entries: Vec<_> = self
                    .library
                    .bin
                    .records
                    .values()
                    .filter(|e| e.visible(now))
                    .collect();
                entries.sort_by_key(|e| std::cmp::Reverse(e.deleted));
                for e in entries {
                    let days = trash::WINDOW
                        .saturating_sub(now.saturating_sub(e.deleted))
                        .div_ceil(trash::DAY);
                    row(
                        "rotate-ccw",
                        &format!(
                            "{}\n{days} day{} left",
                            e.title,
                            if days == 1 { "" } else { "s" }
                        ),
                        &format!("recover:{}", e.key),
                    );
                }
                "Trash"
            }
            "settings" => {
                row("folder-open", "PDFs & imports", "files");
                row("file-text", "Obsidian vault", "vault");
                row(
                    "refresh-cw",
                    if self.updates.badge() {
                        "Sync & services  •"
                    } else {
                        "Sync & services"
                    },
                    "services",
                );
                #[cfg(feature = "kindle")]
                if resume::card_enabled() {
                    row("eye", "Show page during sleep · On", "sleepCard");
                } else {
                    row("eye-off", "Show page during sleep · Off", "sleepCard");
                }
                let now = stamp();
                let n = self
                    .library
                    .bin
                    .records
                    .values()
                    .filter(|e| e.visible(now))
                    .count();
                row(
                    "trash-2",
                    &if n > 0 {
                        format!("Trash  ·  {n}")
                    } else {
                        "Trash".into()
                    },
                    "trash",
                );
                "Settings"
            }
            "library" | "search" | "stars" | "pick" => {
                let mut ids: Vec<_> = (0..self.books.len()).collect();
                ids.sort_by_key(|&i| {
                    let book = &self.books[i];
                    (
                        self.menu == "library" && !book.star,
                        book.demo,
                        std::cmp::Reverse(book.updated),
                        &book.id,
                    )
                });
                for i in ids {
                    let book = &self.books[i];
                    if self.empty_sheet(book) {
                        continue;
                    }
                    if self.menu == "stars" && !book.star || self.menu == "pick" && i == self.idx {
                        continue;
                    }
                    let mut page = book.pos;
                    if self.menu == "search"
                        && !format!("{} {}", book.folder, book.title)
                            .to_lowercase()
                            .contains(&self.query)
                    {
                        if let Some(j) = book.pages.iter().position(|p| {
                            p.visible().any(|o| {
                                o.kind != "art" && o.text.to_lowercase().contains(&self.query)
                            })
                        }) {
                            page = j
                        } else {
                            continue;
                        }
                    }
                    row(
                        if book.star {
                            "starred"
                        } else if book.pdf.is_empty() {
                            "notebook-pen"
                        } else {
                            "file-text"
                        },
                        &format!("{}  /  {}", book.folder, book.title),
                        &format!(
                            "{}:{i}:{page}",
                            if self.menu == "pick" && self.anchor.0 >= 0. && book.pages.len() > 1 {
                                "choosePage"
                            } else if self.menu == "pick" {
                                "attach"
                            } else {
                                "open"
                            }
                        ),
                    )
                }
                match self.menu.as_str() {
                    "search" => "Search results",
                    "pick" => "Link to a notebook",
                    "stars" => "Starred",
                    _ => "Folio",
                }
            }
            "more" => {
                if b.overflow().is_some() {
                    row("expand", "Fit old content to page", "fitContent");
                }
                for (icon, label, cmd) in [
                    ("file-plus-2", "Add page", "add"),
                    ("grid-2x2", "All pages", "pages"),
                    ("list-checks", "Add task", "task"),
                    ("file-pen-line", "Rename notebook", "rename"),
                    ("folder-input", "Change folder", "folder"),
                    ("grid-2x2", "Paper style", "paper"),
                    ("link-2", "Links & backlinks", "links"),
                    ("file-down", "Export PDF", "export"),
                    ("sparkles", "Ask Folio", "ask"),
                    ("expand", "Focus mode", "focus"),
                    ("circle-help", "Shortcuts & gestures", "help"),
                    ("x", "Close Folio", "quit"),
                ] {
                    if cmd == "help" && b.pdf.is_empty() {
                        if b.layered {
                            row("grid-2x2", "Show layers", "showLayers")
                        } else {
                            row("grid-2x2", "Upgrade to layers", "upgradeLayers")
                        }
                    }
                    if cmd != "paper" || !b.is_pdf() {
                        row(icon, label, cmd)
                    }
                }
                "Notebook"
            }
            "files" => {
                row("refresh-cw", "Refresh import folder", "files");
                for (i, book) in self.books.iter().enumerate() {
                    if !book.pdf.is_empty() {
                        row("book-open", &book.title, &format!("open:{i}:{}", book.pos))
                    }
                }
                for (i, t) in self.files.iter().enumerate() {
                    row("file-text", t, &format!("file:{i}"))
                }
                "Open a PDF"
            }
            "vault" => {
                row("file-plus-2", "", "vaultTools");
                for (i, f) in self.vault.folders.iter().enumerate() {
                    row("folder", vault::leaf(f), &format!("folderOpen:{i}"));
                }
                for (i, f) in self.files.iter().enumerate() {
                    let icon = if f.to_ascii_lowercase().ends_with(".svg") {
                        "pen-line"
                    } else {
                        "file-text"
                    };
                    let caption = if self.vault.filter.is_empty() {
                        vault::title(f).into()
                    } else {
                        format!(
                            "{}\n{}",
                            vault::title(f),
                            if vault::parent(f).is_empty() {
                                "Vault"
                            } else {
                                vault::parent(f)
                            }
                        )
                    };
                    row(icon, &caption, &format!("vaultFile:{i}"))
                }
                "Obsidian vault"
            }
            "review" => {
                for (i, t) in self.files.iter().enumerate() {
                    row("files", &format!("Keep both · {t}"), &format!("both:{i}"))
                }
                "Sync conflicts"
            }
            "services" => {
                row("cloud", "WebDAV & Cloudflare R2", "connection");
                if self.sync {
                    row("refresh-cw", "Sync now", "sync");
                }
                row("files", "Review conflicts", "review");
                row("file-text", "Open Markdown & SVG", "vault");
                row(
                    if self.pdf_sync { "check" } else { "file-text" },
                    if self.pdf_sync {
                        "Sync imported PDFs · On"
                    } else {
                        "Sync imported PDFs · Off"
                    },
                    "pdfSync",
                );
                row(
                    "clock-3",
                    if self.sync {
                        "On open, wake & every 5 min"
                    } else {
                        "Sync off · local notes only"
                    },
                    "noop",
                );
                row(
                    "refresh-cw",
                    if self.updates.badge() {
                        "Software updates  •"
                    } else {
                        "Software updates"
                    },
                    "update:open",
                );
                if !self.status.is_empty() {
                    row("clock-3", &self.status, "noop")
                }
                "Sync & services"
            }
            "tasks" => {
                row("plus", "Add task here", "task");
                for (i, b) in self.books.iter().enumerate() {
                    for (j, p) in b.pages.iter().enumerate() {
                        for o in p.visible() {
                            if o.kind == "task" && !o.done {
                                row(
                                    "square",
                                    &format!("{}  /  {}", b.title, o.text),
                                    &format!("open:{i}:{j}"),
                                )
                            }
                        }
                    }
                }
                "Open tasks"
            }
            "ask" => {
                row("scan-text", "Transcribe handwriting", "ai:transcribe");
                row("align-left", "Organize notes", "ai:organize");
                row("list-checks", "Extract tasks", "ai:tasks");
                row("message-square-text", "Ask a question", "question");
                row("file-text", "Review saved drafts", "vault");
                "Ask Folio"
            }
            "paper" => {
                for (i, t) in ["Dots", "Lines", "Grid", "Blank"].iter().enumerate() {
                    row(
                        if b.paper == PAPERS[i] {
                            "check"
                        } else {
                            "grid-2x2"
                        },
                        t,
                        &format!("paper:{i}"),
                    )
                }
                "Paper"
            }
            "choosePage" => {
                let dest = &self.books[self.pick_id];
                for i in 0..dest.pages.len() {
                    row(
                        "file-text",
                        &format!("Page {} · {}", i + 1, dest.title),
                        &format!("attach:{}:{i}", self.pick_id),
                    )
                }
                "Choose a page"
            }
            "web" => {
                for line in self
                    .board
                    .wrap(&self.url, 245., 16., FONT)
                    .into_iter()
                    .take(7)
                {
                    row("link-2", &line, "noop")
                }
                if cfg!(any(windows, target_os = "macos")) {
                    row("external-link", "Open in browser", "browse")
                }
                row("x", "Close", "close");
                "Web link"
            }
            "links" => {
                row("plus", "Link a notebook", "pickHere");
                for i in self.targets() {
                    row(
                        "arrow-right",
                        &format!("PDF · Page {}", i + 1),
                        &format!("open:{}:{i}", self.idx),
                    )
                }
                if let Some(p) = &self.pdf {
                    for (i, (_, url)) in p.web.iter().enumerate() {
                        row("external-link", url, &format!("web:{i}"))
                    }
                }
                for i in self.links() {
                    let d = &self.books[i];
                    row("link-2", &d.title, &format!("open:{i}:{}", d.pos))
                }
                "Links & backlinks"
            }
            "pages" => {
                row("plus", "Add page", "add");
                for (i, p) in b.pages.iter().enumerate() {
                    let t = p
                        .visible()
                        .find(|o| matches!(o.kind.as_str(), "text" | "heading" | "task"))
                        .map(|o| o.text.lines().next().unwrap_or(""))
                        .unwrap_or("");
                    row(
                        if b.pos == i { "check" } else { "file" },
                        &format!("Page {}   {t}", i + 1),
                        &format!("open:{}:{i}", self.idx),
                    )
                }
                "Pages"
            }
            _ => {
                for (i, t) in [
                    "Tap a PDF link to jump",
                    "Drag across a link to write",
                    "Tap a checkbox to complete it",
                    "Select an object to move or delete",
                    "G   Lasso ink to move or transcribe",
                    "Tap the active pen for style & width",
                    "Tap the percentage to reset zoom",
                    "Swipe to turn a page",
                    "P   Pen       E   Erase       H   Pan",
                    "V   Select    T   Text        F   Focus",
                    "Arrows   Previous / next",
                    "Esc   Close or go back",
                ]
                .iter()
                .enumerate()
                {
                    row(if i < 7 { "hand" } else { "keyboard" }, t, "noop")
                }
                "Quick guide"
            }
        };
        let limit = row_limit(&self.menu);
        let supports = selection::supports(&self.menu);
        let row_keys: Vec<_> = rows.iter().map(|r| self.row_identity(&r.2)).collect();
        self.library.all = row_keys.iter().flatten().cloned().collect();
        let disposable = !self.empty_sheet(self.b());
        let choosing = self.library.selecting;
        let wide = matches!(
            self.menu.as_str(),
            "library"
                | "settings"
                | "trash"
                | "pick"
                | "files"
                | "vault"
                | "review"
                | "search"
                | "tasks"
                | "stars"
                | "services"
        );
        let g = &mut self.board;
        let w = if wide { 421. } else { 333. };
        let left = if wide { 0. } else { 744. - w - 17. };
        let top = if wide { 0. } else { 75. };
        let h = if wide {
            992.
        } else {
            (rows.len().min(limit) as f32 * 53. + 101.)
                + if rows.len() > limit || self.menu == "ask" {
                    67.
                } else {
                    0.
                }
        };
        let panel = a(left, top, w, h);
        if wide {
            g.fill(panel, BG);
            g.fill(a(w, 0., 1., 992.), 65)
        } else {
            g.round(panel, 16., BG, 0.);
            g.round(panel, 16., 65, 1.)
        }
        g.hit(panel, "noop");
        let heading = if choosing {
            format!("{} selected", self.library.selected.len())
        } else {
            name.into()
        };
        if self.menu == "vault"
            && !choosing
            && (!self.vault.dir.is_empty() || !self.vault.filter.is_empty())
        {
            let searching = !self.vault.filter.is_empty();
            let label = if searching {
                &self.vault.filter
            } else {
                vault::leaf(&self.vault.dir)
            };
            let breadcrumb = if searching {
                "Search results"
            } else if vault::parent(&self.vault.dir).is_empty() {
                "Vault"
            } else {
                vault::leaf(vault::parent(&self.vault.dir))
            };
            g.icon("chevron-left", 28., 37., 23., BLACK);
            g.text(&g.fit(breadcrumb, 203., 14., FONT), 50., 27., 14., FONT, 78);
            g.text(&g.fit(label, 203., 21., BOLD), 50., 54., 21., BOLD, BLACK);
            g.hit(a(0., 0., 257., 70.), "vaultUp");
        } else if self.menu == "settings" {
            g.icon("chevron-left", 28., 37., 23., BLACK);
            g.text("Settings", 52., 46., 23., BOLD, BLACK);
            g.hit(a(0., 0., 200., 70.), "library");
        } else {
            g.text(&heading, left + 24., top + 46., 23., BOLD, BLACK);
        }
        if supports && !self.library.all.is_empty() {
            g.center(
                if choosing { "Done" } else { "Select" },
                304.,
                44.,
                16.,
                BOLD,
                BLACK,
            );
            g.hit(
                a(262., 10., 87., 54.),
                if choosing { "stopSelect" } else { "selectMode" },
            );
        }
        #[cfg(feature = "kindle")]
        if self.menu == "more" {
            g.center("Refresh", left + w - 152., top + 43., 16., BOLD, BLACK);
            g.hit(a(left + w - 188., top + 12., 72., 50.), "refreshPanel");
        }
        if self.menu == "more" && disposable {
            g.button(
                "trash-2",
                left + w - 89.,
                top + 37.,
                20.,
                BLACK,
                "currentTrash",
            );
        }
        g.button("x", left + w - 36., top + 37., 23., BLACK, "close");
        g.fill(a(left + 22., top + 72., w - 44., 0.8), 158);
        let first_row = if self.menu == "library" {
            for (i, (icon, label, action)) in [
                ("file-plus-2", "New notebook", "new"),
                ("calendar-days", "Today", "today"),
                ("search", "Search Notebooks", "find"),
                ("star", "Starred", "stars"),
                ("list-checks", "Open Tasks", "tasks"),
            ]
            .into_iter()
            .enumerate()
            {
                let y = 103. + i as f32 * 53.;
                let color = if choosing { 154 } else { BLACK };
                g.icon(icon, 36., y, 21., color);
                g.text(label, 65., y + 6., 17., FONT, color);
                if !choosing {
                    g.hit(a(6., y - 26., w - 12., 52.), action);
                }
            }
            g.fill(a(22., 348., w - 44., 0.9), 155);
            382.
        } else {
            top + 103.
        };
        for (i, (icon, label, cmd)) in rows.iter().skip(self.offset).take(limit).enumerate() {
            let y = first_row + 53. * i as f32;
            if cmd == "vaultTools" {
                if choosing {
                    g.text("Choose files to move to Trash", 24., 109., 16., FONT, 74);
                } else {
                    let search = !self.vault.filter.is_empty();
                    let tools = if search {
                        [
                            ("arrow-left", "Back", "vaultUp"),
                            ("search", "Find", "vaultSearch"),
                            ("folder", "Root", "vaultRoot"),
                        ]
                    } else {
                        [
                            ("file-plus-2", "Note", "newmd"),
                            ("folder", "Folder", "newFolder"),
                            ("search", "Find", "vaultSearch"),
                        ]
                    };
                    for (j, (icon, label, action)) in tools.into_iter().enumerate() {
                        let x = 36. + j as f32 * 138.;
                        g.icon(icon, x, y, 20., BLACK);
                        g.text(label, x + 22., y + 6., 16., BOLD, BLACK);
                        g.hit(a(x - 28., y - 25., 130., 50.), action);
                    }
                    if rows.len() == 1 {
                        g.icon(
                            if search { "search-x" } else { "folder-open" },
                            210.,
                            332.,
                            36.,
                            85,
                        );
                        g.center(
                            if search {
                                "No matching notes"
                            } else {
                                "This folder is empty"
                            },
                            210.,
                            383.,
                            19.,
                            BOLD,
                            54,
                        );
                    }
                }
                g.fill(a(20., 129., 381., 0.8), 177);
                continue;
            }
            let key = row_keys[self.offset + i].as_ref().map(|p| &p.0);
            let disabled = choosing && key.is_none();
            let color = if disabled { 154 } else { BLACK };
            let x = left + 36.;
            if choosing && key.is_some() {
                let selected = key.is_some_and(|k| self.library.selected.contains_key(k));
                let rect = a(x - 10., y - 10., 20., 20.);
                g.round(rect, 4., BLACK, if selected { 0. } else { 1.4 });
                if selected {
                    g.icon("check", x, y, 16., 255);
                }
            } else {
                g.icon(icon, x, y, 21., color)
            }
            if cmd.starts_with("folderOpen:") {
                g.text(
                    &g.fit(label, 292., 17., BOLD),
                    65.,
                    y + 6.,
                    17.,
                    BOLD,
                    color,
                );
                g.icon("chevron-right", 383., y, 19., color);
            } else if self.menu == "trash" || self.menu == "vault" && !self.vault.filter.is_empty()
            {
                let (title, days) = label.rsplit_once('\n').unwrap_or((label, ""));
                let title = g.fit(title, w - 93., 17., FONT);
                g.text(&title, left + 65., y - 3., 17., FONT, color);
                g.text(days, left + 65., y + 17., 13.5, FONT, 85);
            } else {
                let text = g.fit(label, w - 91., 17., FONT);
                g.text(&text, left + 65., y + 6., 17., FONT, color);
            }
            g.hit(
                a(left + 6., y - 26., w - 12., 52.),
                if disabled { "noop" } else { cmd.as_str() },
            );
        }
        if rows.is_empty() {
            if self.menu == "trash" {
                g.icon("trash-2", 210., 363., 36., 78);
                g.center("Trash is empty", 210., 419., 20., BOLD, 43);
            } else {
                g.text(
                    "Nothing here yet",
                    left + 24.,
                    first_row + 13.,
                    17.,
                    FONT,
                    100,
                );
            }
        }
        if rows.len() > limit {
            let y = if self.menu == "files" {
                812.
            } else if supports {
                858.
            } else {
                top + h - 51.
            };
            g.center(
                &format!(
                    "{} / {}",
                    self.offset / limit + 1,
                    rows.len().div_ceil(limit)
                ),
                left + w / 2.,
                y + 6.,
                16.,
                FONT,
                65,
            );
            if self.offset > 0 {
                g.button("chevron-left", left + 50., y, 22., BLACK, "lessRows")
            }
            if self.offset + limit < rows.len() {
                g.button("chevron-right", left + w - 50., y, 22., BLACK, "moreRows")
            }
        }
        if self.menu == "ask" {
            g.text(
                "Sends this page’s ink to your",
                left + 24.,
                top + h - 50.,
                15.,
                FONT,
                68,
            );
            g.text(
                "configured vision provider.",
                left + 24.,
                top + h - 27.,
                15.,
                FONT,
                68,
            );
        }
        if self.menu == "services" {
            g.fill(a(24., 784., 373., 1.), 145);
            g.text("Reset library", 26., 824., 16., BOLD, 75);
            for (y, label, detail, cmd) in [
                (
                    870.,
                    "Clear this device…",
                    "Pause sync and keep R2 copies",
                    "clearDevice",
                ),
                (
                    947.,
                    "Erase everywhere…",
                    "Clear R2 and all linked devices",
                    "clearShared",
                ),
            ] {
                g.icon("trash-2", 36., y, 21., BLACK);
                g.text(label, 65., y - 2., 17., BOLD, BLACK);
                g.text(detail, 65., y + 20., 14., FONT, 80);
                g.hit(a(8., y - 33., 403., 69.), cmd);
            }
        }
        if self.menu == "files" && !choosing {
            let import = if cfg!(windows) {
                "Windows    File / Import PDF…    Ctrl+O"
            } else {
                "Mac    File / Import PDF…"
            };
            g.text(import, 24., 876., 16., FONT, 75);
            g.text(
                "Scribe    Copy a PDF to folio/import",
                24.,
                909.,
                16.,
                FONT,
                75,
            );
        }
        if supports {
            self.selection_footer()
        }
    }
}
impl App {
    pub(crate) fn letter_keys(g: &mut Board, shifted: bool, redraw: bool) {
        if redraw {
            g.hits.retain(|(rect, cmd)| {
                !(cmd.starts_with("char:") && (660.0..916.0).contains(&rect.y))
            });
        }
        for (i, line) in KEYS.iter().enumerate() {
            let y = 692. + 64. * i as f32;
            for (j, c) in line.chars().enumerate() {
                let x = 372. + (j as f32 - (line.len() - 1) as f32 / 2.) * 72.;
                if redraw {
                    g.fill(a(x - 22., y - 18., 44., 36.), BG);
                } else {
                    g.round(a(x - 32., y - 27., 64., 54.), 9., 100, 1.);
                }
                let ch = if shifted { shift(c) } else { c };
                g.center(&ch.to_string(), x, y + 8., 21., FONT, BLACK);
                g.hit(a(x - 35., y - 31., 70., 62.), format!("char:{ch}"));
            }
        }
    }
    fn keyboard(&mut self) {
        let reset = self.reset_form();
        let layer = self.entry.mode == "layerName";
        if layer {
            self.layer_keyboard();
        } else if reset {
            self.reset_header();
        } else {
            self.draw_input();
        }
        let g = &mut self.board;
        let e = &self.entry;
        if !reset && !layer {
            g.button("x", 38., 38., 24., BLACK, "close");
            let t = g.fit(&e.title, 362., 21., BOLD);
            g.text(&t, 78., 45., 21., BOLD, BLACK);
            g.center("Select all", 526., 44., 17., BOLD, BLACK);
            g.hit(a(457., 8., 137., 55.), "selectText");
            g.round(a(611., 16., 108., 44.), 11., BLACK, 0.);
            g.center("Done", 665., 44., 17., BOLD, 255);
            g.hit(a(610., 8., 117., 55.), "done");
            g.fill(a(0., 75., 744., 1.), 160);
            if e.mode.starts_with("dav-") {
                let hint = match e.mode.as_str() {
                    "dav-url" => "Enter a Worker hostname to add https:// and /dav/ automatically.",
                    "dav-pass" => "Use the Worker’s app password. Tap × to cancel.",
                    _ => "The default username is folio.",
                };
                g.text(hint, 35., 375., 17., FONT, 70);
                for (i, line) in [":/.-_@+=!?", "%&*#~$()[]"].iter().enumerate() {
                    for (j, ch) in line.chars().enumerate() {
                        let x = 48. + 72. * j as f32;
                        let y = 454. + 62. * i as f32;
                        g.round(a(x - 31., y - 26., 62., 52.), 9., 120, 1.);
                        g.center(&ch.to_string(), x, y + 7., 21., FONT, BLACK);
                        g.hit(a(x - 34., y - 29., 68., 58.), format!("char:{ch}"));
                    }
                }
            }
        }
        for (i, (label, key)) in [
            ("Start", "home"),
            ("PgUp", "pageUp"),
            ("←", "left"),
            ("→", "right"),
            ("PgDn", "pageDown"),
            ("End", "end"),
            ("Clear", "clear"),
        ]
        .iter()
        .enumerate()
        {
            let x = if reset {
                match *key {
                    "home" => 75.,
                    "left" => 223.,
                    "right" => 371.,
                    "end" => 519.,
                    "clear" => 667.,
                    _ => continue,
                }
            } else {
                66. + 102. * i as f32
            };
            match *key {
                "left" => g.icon("arrow-left", x, 615., 20., BLACK),
                "right" => g.icon("arrow-right", x, 615., 20., BLACK),
                _ => g.center(label, x, 621., 17., FONT, 45),
            }
            let w = if reset { 136. } else { 100. };
            g.hit(a(x - w / 2., 585., w, 56.), *key);
        }
        g.fill(a(0., 648., 744., 1.), 150);
        Self::letter_keys(g, e.shift, false);
        for (x, w, k, cmd) in [
            (13., 99., "Shift", "shift"),
            (120., 84., "-", "char:-"),
            (212., 219., "Space", "space"),
            (439., 129., "Delete", "del"),
            if reset {
                (576., 155., "Cancel", "close")
            } else {
                (576., 155., if layer { "Save" } else { "Return" }, "return")
            },
        ] {
            g.round(a(x, 922., w, 55.), 9., 80, 1.);
            g.center(k, x + w / 2., 957., 17., FONT, BLACK);
            g.hit(a(x, 918., w, 63.), cmd)
        }
        self.entry.frame = (!reset && self.msg.is_empty()).then_some(e.shift);
    }
}
pub fn shift(c: char) -> char {
    let base = "1234567890-=,./;[]'";
    if let Some(i) = base.find(c) {
        "!@#$%^&*()_+<>?:{}\"".chars().nth(i).unwrap_or(c)
    } else {
        c.to_ascii_uppercase()
    }
}
