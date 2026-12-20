use super::*;
pub fn read_book(id: &str) -> R<Book> {
    if !validid(id) {
        return Err("Invalid id".into());
    }
    Book::load(&root().join("books").join(format!("{id}.json")))
}
pub fn slug(t: &str) -> String {
    let s: String = t
        .chars()
        .take(70)
        .map(|c| {
            if c.is_control() || "/\\:;?*\"|<>[]#^".contains(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    let name = s.trim_matches([' ', '.']);
    #[cfg(windows)]
    if dav::reserved(name) {
        return format!("_{name}");
    }
    name.to_string()
}
// On the Scribe a highlighter darkens paper without covering darker ink.
// Paint the translucent washes first, then the pens. Preserve the same order
// in the editable stroke list for readers that ignore our marker tag.
fn svg(ink: &[Item]) -> Vec<u8> {
    use std::fmt::Write;
    let mut paths = String::new();
    let mut strokes = vec![];
    let mut wash = None;
    let is_marker = |o: &&Item| o.kind == "marker";
    for o in ink
        .iter()
        .filter(is_marker)
        .chain(ink.iter().filter(|o| !is_marker(o)))
    {
        let mut points = vec![];
        let mut path = String::new();
        let marker = o.kind == "marker";
        let color = if marker {
            "#000000".to_owned()
        } else {
            format!("#{:02x}{:02x}{:02x}", o.gray, o.gray, o.gray)
        };
        // Apply opacity once to the group so repeated passes of the same
        // marker stay the same shade, including where the paths overlap.
        let opacity = f64::from(255 - o.gray) / 255.;
        let next = marker.then_some(o.gray);
        if wash != next {
            if wash.is_some() {
                paths.push_str("</g>");
            }
            if marker {
                let _ = writeln!(paths, r#"<g opacity="{opacity}">"#);
            }
            wash = next;
        }
        for (i, p) in o.points.iter().enumerate() {
            let [x, y, pressure] = *p;
            points.push(json!({"x":x,"y":y,"pressure":pressure}));
            let _ = write!(path, "{}{x:.2} {y:.2} ", if i == 0 { "M" } else { "L" });
        }
        if points.len() == 1 {
            path.push_str("l0.01 0")
        }
        let mut stroke = json!({"color":color,"opacity":1,"width":o.size,"points":points});
        if marker {
            stroke["kind"] = json!("marker");
            stroke["opacity"] = json!(opacity);
        }
        strokes.push(stroke);
        let _ = writeln!(
            paths,
            r#"<path d="{path}" fill="none" stroke="{color}" stroke-width="{}" stroke-linejoin="round" stroke-linecap="round"/>"#,
            o.size
        );
    }
    if wash.is_some() {
        paths.push_str("</g>");
    }
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="744" height="992" viewBox="0 0 744 992"><rect width="100%" height="100%" fill="white"/>{paths}<desc class="hwm-strokes">{}</desc></svg>"#,Value::Array(strokes)).into_bytes()
}
pub fn read_ink(path: &Path) -> R<Book> {
    if fs::metadata(path)?.len() > CAP {
        return Err("SVG over 16 MB".into());
    }
    let s = fs::read_to_string(path)?;
    let doc = roxmltree::Document::parse(&s)?;
    let data = doc
        .descendants()
        .find(|n| n.attribute("class") == Some("hwm-strokes"))
        .and_then(|n| n.text())
        .ok_or("Expected Inline Handwriting stroke data")?;
    let strokes: Vec<Value> = serde_json::from_str(data)?;
    let get = |k| {
        doc.root_element()
            .attribute(k)
            .and_then(|s| s.trim_end_matches("px").parse::<f32>().ok())
            .unwrap_or(744.)
            .clamp(1., 50000.)
    };
    let scale = (744. / get("width")).min(992. / get("height"));
    let mut book = Book::new(
        "Imported",
        &path.file_stem().unwrap_or_default().to_string_lossy(),
    );
    // Folio through 0.4.1 lost the tool tag, but used a fixed marker
    // signature. Limit the compatibility rule to Folio's original SVG layout.
    let old_folio = s.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" width="744" height="992" viewBox="0 0 744 992"><rect width="100%" height="100%" fill="white"/>"#);
    for stroke in strokes {
        let opacity = stroke["opacity"].as_f64().unwrap_or(1.).clamp(0., 1.);
        let width = stroke["width"].as_f64().unwrap_or(2.) as f32;
        let legacy = old_folio
            && stroke.get("kind").is_none()
            && opacity == 1.
            && width == 17.
            && stroke["color"] == "#c1c1c1";
        let mut o = Item::at(
            if legacy || stroke["kind"] == "marker" {
                "marker"
            } else {
                "pen"
            },
            Area::default(),
            "",
            (width * scale).clamp(0.5, 60.),
        );
        let gray = stroke["color"]
            .as_str()
            .and_then(|s| s.get(1..3))
            .and_then(|v| u8::from_str_radix(v, 16).ok())
            .unwrap_or(22);
        o.gray = (255. - f64::from(255 - gray) * opacity).round() as u8;
        for p in stroke["points"].as_array().ok_or("Missing SVG points")? {
            let x = p["x"].as_f64().ok_or("Invalid SVG coordinate")? as f32 * scale;
            let y = p["y"].as_f64().ok_or("Invalid SVG coordinate")? as f32 * scale;
            if !(-2000.0..3000.).contains(&x) || !(-2000.0..3000.).contains(&y) {
                return Err("Ink beyond page bounds".into());
            }
            o.add([
                x,
                y,
                p["pressure"].as_f64().unwrap_or(0.5).clamp(0., 1.) as f32,
            ])
        }
        if !o.points.is_empty() {
            book.items_mut().push(o)
        }
    }
    Ok(book)
}
// Generated previews have their own revision. Never overwrite a file edited from Obsidian.
pub fn write_owned(state: &mut Value, rel: &str, local: &str, data: &[u8]) -> R<()> {
    layout::check(&notes(), local)?;
    let path = notes().join(local);
    let sum = hash(data);
    let current = fs::read(&path).ok().map(|v| hash(&v));
    if current.as_deref() != Some(&sum) {
        if let Some(old) = current {
            if state[rel] != old {
                return Err(format!("Externally edited file kept · {rel}").into());
            }
        }
        put(&path, data)?;
    }
    state[rel] = Value::String(sum);
    Ok(())
}
pub fn mirror() -> R<usize> {
    mirror_vault(false)
}
// Do not serialize a second copy of every notebook on local autosaves.
fn mirror_vault(publish_books: bool) -> R<usize> {
    let _lock = file_lock(".folio-edit.lock")?;
    let mut map = layout::Layout::migrate()?;
    let pdf_on = pdfsync::enabled()?;
    let file = root().join("folio-v2-mirror.json");
    let mut state = jsonfile(&file)?;
    let mut count = 0;
    let mut board = None;
    let mut issues = None;
    let bin = trash::load()?;
    for f in fs::read_dir(root().join("books"))?.flatten() {
        if f.path().extension().is_none_or(|s| s != "json") {
            continue;
        }
        let Ok(mut b) = Book::load(&f.path()) else {
            continue;
        };
        if b.demo || bin.blocked(&trash::book_key(&b.id)) {
            continue;
        }
        let is_pdf = !b.pdf.is_empty();
        if is_pdf && !pdf_on && state[&b.id]["shared"] == true {
            continue;
        }
        let shared = is_pdf && pdf_on;
        let base = state[&b.id]["index"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let mut name = slug(&b.title);
                while name.len() > 160 {
                    name.pop();
                }
                if name.is_empty() {
                    name = "Notebook".into();
                }
                format!("Notebooks/{name} · {}.md", b.id)
            });
        let local = map.register(&base)?;
        let notebook = publish_books && !is_pdf && trash::generated(&b.id);
        if notebook {
            map.register(&pdfsync::keys(&b.id).1)?;
        }
        map.save()?;
        let mut md = format!("# {}\n\n", b.title);
        let mut document = None;
        let mut assets = json!({});
        if shared {
            if let Err(e) = pdfsync::original(&b, &mut map) {
                issues = Some(e.to_string());
                continue;
            }
            state[&b.id]["shared"] = json!(true);
            md += "[Open original PDF](Original.pdf)\n\n";
        }
        let page_key = |i: usize, p: &Page| {
            let simple = !(shared && p.pdf.is_some())
                && p.visible()
                    // A textured or variable-width stroke cannot be represented
                    // faithfully by the single-width Inline Handwriting SVG.
                    // Use the mixed-media PNG preview and editable .folio layer.
                    .all(|o| o.brush.plain() && matches!(o.kind.as_str(), "pen" | "marker"));
            format!(
                "Ink/HTMD_{}_{}.{}",
                b.id,
                i + 1,
                if simple { "svg" } else { "png" }
            )
        };
        for (i, p) in b.pages.iter().enumerate() {
            if p.visible().next().is_some() || b.layered {
                map.register(&page_key(i, p))?;
            }
        }
        map.save()?;
        for i in 0..b.pages.len() {
            b.pos = i;
            let p = &b.pages[i];
            if !b.layered && p.visible().next().is_none() {
                continue;
            }
            let overlay = shared && p.pdf.is_some();
            let rel = page_key(i, p);
            let simple = rel.ends_with(".svg");
            let image = map.register(&rel)?;
            // Only the visible composite belongs in generated previews. Also
            // overwrite a formerly visible last layer with a blank preview.
            let composite;
            let items = if b.layered {
                composite = p.visible().cloned().collect::<Vec<_>>();
                &composite
            } else {
                &p.base.items
            };
            let mut h = hash(&serde_json::to_vec(items)?);
            if overlay {
                h = format!("pdf-v1:{}:{h}", b.pdf);
            }
            if simple && items.iter().any(|item| item.kind == "marker") {
                // Refresh old, unchanged previews once. write_owned still
                // protects vault files edited outside Folio.
                h.insert_str(0, "marker-v2:");
            }
            // Refresh old felt previews once per image. Keep this cache local
            // so older editors accept the new PNG without re-exporting it.
            let felt = items.iter().any(|o| o.brush == Brush::Felt);
            let refresh = felt && state["felt_v2"][&rel] != state["owned"][&rel];
            if refresh || state["versions"][&rel] != h || !notes().join(&image).exists() {
                let data = if simple {
                    svg(items)
                } else {
                    let canvas = board.get_or_insert_with(Board::new);
                    if let Some(page) = p.pdf.filter(|_| shared) {
                        if document.is_none() {
                            document =
                                Some(pdf::Document::open(&root().join("documents").join(&b.pdf))?);
                        }
                        let paper = document.as_ref().unwrap().render(page)?;
                        canvas.page(&b, Some(&paper), View::default());
                    } else {
                        canvas.clear(255);
                        canvas.ink(items, View::default());
                    }
                    canvas.pix.encode_png()?
                };
                if let Err(e) = write_owned(&mut state["owned"], &rel, &image, &data) {
                    issues = Some(e.to_string());
                    // Keep the Markdown embed when the existing preview belongs
                    // to the user. Leave its version pending for a future retry.
                    if !notes().join(&image).is_file() {
                        continue;
                    }
                } else {
                    state["versions"][&rel] = Value::String(h);
                    if felt {
                        state["felt_v2"][&rel] = state["owned"][&rel].clone();
                    }
                    count += 1;
                }
            }
            if (shared || notebook) && state["owned"][&rel].is_string() {
                assets[&rel] = json!([state["owned"][&rel], state["versions"][&rel]]);
            }
            let relative = image
                .strip_prefix(local.rsplit_once('/').unwrap().0)
                .and_then(|s| s.strip_prefix('/'))
                .ok_or("Page outside notebook")?;
            md += &format!("## Page {}\n\n", i + 1);
            if overlay {
                md += &format!("[Open page {}](Original.pdf#page={})\n\n", i + 1, i + 1);
            }
            md += &format!("![]({relative})\n\n");
            for o in items {
                match o.kind.as_str() {
                    "task" => md += &format!("- [{}] {}\n", if o.done { "x" } else { " " }, o.text),
                    "text" | "heading" => md += &format!("{}\n\n", o.text),
                    _ => {}
                }
            }
        }
        if let Err(e) = write_owned(&mut state["owned"], &base, &local, md.as_bytes()) {
            issues = Some(e.to_string())
        }
        if shared || notebook {
            assets[&base] = json!([hash(md.as_bytes()), null]);
            if let Err(e) = pdfsync::publish(&b, &map, &mut state, &assets) {
                issues = Some(e.to_string());
            }
        }
        state[&b.id]["index"] = Value::String(base);
    }
    map.save()?;
    put(&file, &serde_json::to_vec(&state)?)?;
    if let Some(msg) = issues {
        return Err(msg.into());
    }
    Ok(count)
}
pub fn job(args: &[String]) -> R<String> {
    let _guard = file_lock(".folio-worker.lock")?;
    if reset::interrupted() {
        return Err("Restart Folio to finish clearing the library".into());
    }
    let cfg = jsonfile(&root().join("folio.json"))?;
    let id = args.get(1).map(|s| s.as_str()).unwrap_or("");
    match args.first().map(|s| s.as_str()).ok_or("Missing job")? {
        "probe" => {
            let input: Value = serde_json::from_reader(std::io::stdin().lock().take(8192))?;
            dav::probe(&input)
        }
        "sync" | "mirror" => {
            trash::maintain()?;
            let sync = args[0] == "sync" && cfg["webdav"]["enabled"] == true;
            let result = mirror_vault(sync);
            if sync {
                let summary = dav::sync(&cfg["webdav"])?;
                if matches!(
                    summary.as_str(),
                    reset::LINKED_RESET | reset::WORKER_CLEARED
                ) {
                    return Ok(summary);
                }
                result?;
                Ok(summary)
            } else {
                let n = result?;
                Ok(format!("Local vault · {n} pages updated"))
            }
        }
        "keep-both" => keep_both(id),
        "import" => {
            if !id.split('/').all(dav::safe) || !id.to_lowercase().ends_with(".svg") {
                return Err("Invalid SVG path".into());
            }
            let b = read_ink(&notes().join(id))?;
            b.save()?;
            Ok(b.id)
        }
        "export" => {
            let book = read_book(id)?;
            pdf::export(&book)?;
            Ok("Saved in Folio → PDFs".into())
        }
        mode => ai(
            &cfg["vision"],
            mode,
            id,
            args.get(2).ok_or("Missing page")?.parse()?,
            args.get(3),
        ),
    }
}
pub fn worker(args: &[String]) -> R<()> {
    let result = job(args);
    let msg = match &result {
        Ok(s) => s.clone(),
        Err(e) => e.to_string(),
    };
    put(&root().join("worker-v2.txt"), msg.as_bytes())?;
    result.map(|_| ())
}
impl App {
    // Only live sessions call this. Workers, data resets and scripted
    // imports must never start a second WebDAV job as a side effect.
    pub fn sync_on_open(&mut self) {
        if !self.sync || updates::safe_mode() || self.reset_job.is_some() {
            return;
        }
        // Share the normal timer and job slot. If a desktop transfer was
        // already in progress at wake, its result handles this request.
        self.open_sync_retry = Some(0);
        if !self.library.sync_job {
            self.due = Instant::now();
        }
    }

    fn retry_open_sync(&mut self) -> bool {
        let Some(attempt) = self.open_sync_retry.take() else {
            return false;
        };
        let Some(delay) = [3, 10, 30, 60].get(attempt).copied() else {
            return false;
        };
        if !self.sync || updates::safe_mode() {
            return false;
        }
        self.open_sync_retry = Some(attempt + 1);
        self.due = Instant::now() + Duration::from_secs(delay);
        true
    }

    pub fn run(&mut self, mode: &str, q: &str) -> R<()> {
        self.flush_ink()?;
        if self.job.is_some() {
            return Err("Finishing another job. Try again shortly.".into());
        }
        self.sync = jsonfile(&root().join("folio.json"))?["webdav"]["enabled"] == true;
        self.job = Some(
            Command::new(std::env::current_exe()?)
                .arg("--worker")
                .args([mode, &self.b().id, &self.b().pos.to_string(), q])
                .env("FOLIO_EDITOR_SYNC", "1")
                .env_remove("FOLIO_PANEL")
                .stdin(std::process::Stdio::null())
                .spawn()?,
        );
        self.silent = mode == "mirror";
        self.library.sync_job = mode == "sync";
        if mode == "sync" || mode == "mirror" {
            self.changed = None;
        }
        if mode == "sync" {
            self.due = Instant::now() + Duration::from_secs(300);
        }
        if !self.silent && !self.library.sync_job {
            self.say(match mode {
                "export" => "Exporting PDF…",
                _ => "Reading this page’s ink…",
            })
        }
        Ok(())
    }
    pub fn tick(&mut self) {
        if self.reset_job.is_some() {
            self.poll_reset(false);
            return;
        }
        if self.writing() {
            self.hold_contact();
            return;
        }
        if !self.dirty {
            self.warm_lasso();
            self.warm_pdf();
        }
        if let Err(err) = self.poll_ink() {
            self.say(&err.to_string());
            return;
        }
        if !self.msg.is_empty() && self.until <= Instant::now() {
            self.msg.clear();
            self.dirty = true
        }
        if self.tick_transcript() {
            return;
        }
        if let Some(job) = self.job.as_mut() {
            if let Ok(Some(exit)) = job.try_wait() {
                self.job = None;
                self.status = fs::read_to_string(root().join("worker-v2.txt"))
                    .unwrap_or_else(|_| "Worker stopped".into());
                let unchanged =
                    self.library.sync_job && exit.success() && self.status == dav::UNCHANGED;
                if self.library.sync_job {
                    self.library.sync_job = false;
                    // Wi-Fi and DNS can return after the first frame. Never
                    // hide an HTTP error, conflict, or user-initiated failure.
                    let retrying = !exit.success()
                        && self.status == CONNECTION_FAILED
                        && !self.library.sync_indicator
                        && self.retry_open_sync();
                    if !retrying {
                        self.open_sync_retry = None;
                    }
                    // Only a user-triggered sync lights the toolbar icon. A scheduled
                    // no-op leaves the canvas, selection and any existing toast alone.
                    self.dirty |= std::mem::take(&mut self.library.sync_indicator);
                    if exit.success() && self.status == reset::LINKED_RESET {
                        if let Err(e) = self.begin_reset(reset::Mode::Linked) {
                            self.say(&e.to_string());
                        }
                        return;
                    }
                    if !unchanged {
                        if let Err(e) = self.flush_ink().and_then(|_| self.reload_bin()) {
                            self.say(&e.to_string())
                        }
                    }
                    if retrying {
                        self.status = "Waiting for connection · retrying sync".into();
                        return;
                    }
                }
                self.connection_result(exit.success());
                if !unchanged && self.menu != "connection" && (!self.silent || !exit.success()) {
                    self.say(&self.status.clone())
                }
            }
            return;
        }
        if self.reset_form()
            || (self.menu == "connection" && self.connection.editing)
            || (self.menu == "edit" && self.entry.mode.starts_with("dav-"))
        {
            return;
        }
        // Don't start sync, cleanup or mirroring between letters of a word.
        if self
            .last_ink
            .is_some_and(|t| t.elapsed() < Duration::from_millis(1500))
        {
            return;
        }
        self.tick_updates();
        if self.library.checked.elapsed() > Duration::from_secs(3600) {
            self.library.checked = Instant::now();
            if let Err(e) = trash::maintain().and_then(|_| self.reload_bin()) {
                self.say(&e.to_string())
            }
        }
        let sync = self.sync && self.due <= Instant::now() && !updates::safe_mode();
        if sync
            || self
                .changed
                .is_some_and(|t| t.elapsed() > Duration::from_secs(4))
        {
            if let Err(e) = self.run(if sync { "sync" } else { "mirror" }, "") {
                self.changed = None;
                if sync {
                    self.open_sync_retry = None;
                    self.due = Instant::now() + Duration::from_secs(300);
                }
                self.say(&e.to_string())
            }
        }
    }
    pub fn finish(&mut self) -> R<()> {
        self.updates.stop();
        self.poll_reset(true);
        self.md_finish()?;
        self.flush_ink()?;
        if let Some(mut child) = self.job.take() {
            if !self.silent && child.try_wait()?.is_none() {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
        if self.changed.is_some() {
            if let Err(e) = mirror() {
                eprintln!("{e}")
            }
        }
        Ok(())
    }
    pub fn writing(&self) -> bool {
        self.drag.is_some()
    }
}
