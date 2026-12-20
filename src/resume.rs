// Kindle-only, single-use view state. No text, credentials, or ink here.
// The notebook and page must still match the editor's normal startup choice.
use super::*;

#[derive(serde::Serialize, serde::Deserialize)]
struct Snapshot {
    book: String,
    page: usize,
    revision: u64,
    view: View,
    focus: bool,
}
impl Snapshot {
    fn capture(book: &Book, view: View, focus: bool) -> Self {
        Self {
            book: book.id.clone(),
            page: book.pos,
            revision: book.updated,
            view,
            focus,
        }
    }
    fn matches(&self, book: &Book) -> bool {
        self.book == book.id
            && self.page == book.pos
            && self.revision == book.updated
            && (0.5..=4.).contains(&self.view.z)
            && self.view.dx.abs() <= SHEET.w * 4.
            && self.view.dy.abs() <= SHEET.h * 4.
    }
}
fn path() -> PathBuf {
    root().join("books/.sleep-view")
}
pub fn save(app: &App) {
    if !app.empty_sheet(app.b()) {
        let snapshot = Snapshot::capture(app.b(), app.view, app.focus);
        if let Err(e) = serde_json::to_vec(&snapshot)
            .map_err(Into::into)
            .and_then(|b| put(&path(), &b))
        {
            eprintln!("Sleep: could not save viewport: {e}");
        }
    }
}
pub fn restore(app: &mut App) {
    let path = path();
    let Ok(file) = fs::File::open(&path) else {
        return;
    };
    let result = serde_json::from_reader::<_, Snapshot>(file.take(1024));
    let _ = fs::remove_file(path);
    if let Ok(snapshot) = result {
        if std::env::var_os("FOLIO_RECOVER").is_none() && snapshot.matches(app.b()) {
            // Pick up any deferred previews even with automatic sync off.
            app.changed = Some(Instant::now());
            app.view = snapshot.view;
            app.focus = snapshot.focus;
            eprintln!("Wake: restored notebook viewport");
        }
    }
}

#[cfg(feature = "kindle")]
pub fn card_enabled() -> bool {
    !root().join("sleep-card-off").try_exists().unwrap_or(true)
}

#[cfg(feature = "kindle")]
pub fn toggle_card() -> R<()> {
    let path = root().join("sleep-card-off");
    if card_enabled() {
        fs::File::create_new(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

// Rebuild only the saved page, never a framebuffer screenshot. This keeps
// keyboards, service credentials and transient selection previews out.
#[cfg(feature = "kindle")]
fn sleep_frame(app: &mut App) -> &[u8] {
    let g = &mut app.board;
    if app.menu.is_empty() && app.reset_job.is_none() {
        g.page(&app.books[app.idx], app.pdf.as_ref(), app.view);
    } else {
        g.clear(BG);
    }
    let card = a(273., 460., 198., 72.);
    g.round(a(card.x, card.y + 3., card.w, card.h), 16., BLACK, 0.);
    g.round(card, 16., 255, 0.);
    g.round(card, 16., BLACK, 1.8);
    // Crescent and a four-point star, in physical black and white.
    g.dot(316., 496., 12., BLACK);
    g.dot(321., 491., 10.8, 255);
    g.line(325., 483., 325., 491., 1.9, BLACK);
    g.line(321., 487., 329., 487., 1.9, BLACK);
    g.dot(325., 487., 1.8, BLACK);
    g.center("Sleeping", 391., 503., 24., BOLD, BLACK);
    g.grayscale()
}

#[cfg(feature = "kindle")]
pub fn prepare_card(app: &mut App) {
    use std::os::{fd::AsFd, unix::fs::FileExt};
    // Only the signed, matching supervisor supplies an anonymous RAM file.
    // Input is already released. No FBInk calls or persistent image files.
    if std::env::var_os("FOLIO_SLEEP_CARD").is_none() || !card_enabled() {
        return;
    }
    let result = std::io::stdin()
        .as_fd()
        .try_clone_to_owned()
        .and_then(|fd| fs::File::from(fd).write_all_at(sleep_frame(app), 0));
    if let Err(e) = result {
        eprintln!("Sleep: could not prepare card: {e}");
    }
}

#[cfg(test)]
#[test]
fn restores_only_same_book_page_and_revision() {
    let mut b = Book::new("Ideas", "Resume");
    let view = View {
        z: 2.,
        dx: -77.,
        dy: -99.,
    };
    let bytes = serde_json::to_vec(&Snapshot::capture(&b, view, true)).unwrap();
    let mut s: Snapshot = serde_json::from_slice(&bytes).unwrap();
    assert!(s.matches(&b) && s.focus && s.view.dx == -77. && s.view.dy == -99. && s.view.z == 2.);
    assert!(!s.matches(&Book::new("Ideas", "Resume")));
    b.pages.push(Page::default());
    b.pos = 1;
    assert!(!s.matches(&b));
    b.pos = 0;
    b.updated += 1;
    assert!(!s.matches(&b));
    b.updated -= 1;
    s.view.z = 100.;
    assert!(!s.matches(&b));
}

#[test]
fn sleep_during_a_stroke() -> R<()> {
    // Give the real save/reopen path its own data folder and environment.
    const CHILD: &str = "FOLIO_SLEEP_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let tmp = std::env::temp_dir().join(format!("folio-sleep-{}", unique()));
        fs::create_dir(&tmp)?;
        let status = Command::new(std::env::current_exe()?)
            .args(["--exact", "resume::sleep_during_a_stroke"])
            .env(CHILD, "1")
            .env("FOLIO_ROOT", &tmp)
            .env_remove("FOLIO_RECOVER")
            .env_remove("FOLIO_PANEL")
            .status()?;
        fs::remove_dir_all(tmp)?;
        assert!(status.success());
        return Ok(());
    }
    let mut app = App::new()?;
    app.add_book(Book::new("Notes", "Before sleep"))?;
    app.action("add")?;
    app.action("in")?;
    app.focus = true;
    app.contact("down", [100., 150., 0.5], None, false, false)?;
    app.contact("move", [160., 255., 0.6], None, false, false)?;
    app.sleep_contact()?;
    app.finish()?;
    save(&app);
    let mut wake = App::new()?;
    restore(&mut wake);
    assert!(!path().exists());
    assert_eq!(wake.b().id, app.b().id);
    assert_eq!(wake.b().pos, 1);
    assert_eq!(wake.b().items().len(), 1);
    assert_eq!(wake.b().items()[0].points.len(), 2);
    assert_eq!(wake.view.z, 1.25);
    assert_eq!(wake.view.dx, app.view.dx);
    assert_eq!(wake.view.dy, app.view.dy);
    assert!(wake.focus && !wake.writing());
    // Only the live editor requests sync after restoring the first frame.
    wake.sync_on_open();
    assert!(wake.open_sync_retry.is_none());
    wake.sync = true;
    wake.sync_on_open();
    assert_eq!(wake.open_sync_retry, Some(0));
    assert!(wake.due <= Instant::now());
    Ok(())
}

#[cfg(all(feature = "kindle", test))]
#[test]
fn sleep_card_uses_only_the_page() -> R<()> {
    const CHILD: &str = "FOLIO_CARD_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        use std::os::fd::FromRawFd;
        let dir = std::env::temp_dir().join(format!("folio-card-{}", unique()));
        fs::create_dir(&dir)?;
        let fd = unsafe { libc::memfd_create(c"test-frame".as_ptr(), libc::MFD_CLOEXEC) };
        assert!(fd >= 0);
        let frame = unsafe { fs::File::from_raw_fd(fd) };
        let status = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "resume::sleep_card_uses_only_the_page",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env("FOLIO_ROOT", &dir)
            .env("FOLIO_SLEEP_CARD", "1")
            .env_remove("FOLIO_PANEL")
            .stdin(frame.try_clone()?)
            .status()?;
        fs::remove_dir_all(dir)?;
        assert!(status.success());
        assert_eq!(frame.metadata()?.len(), (W * H) as u64);
        return Ok(());
    }

    let mut app = App::new()?;
    app.action("settings")?;
    app.repaint();
    assert!(app
        .board
        .hits
        .iter()
        .any(|(_, action)| action == "sleepCard"));
    app.action("sleepCard")?;
    assert!(!card_enabled());
    prepare_card(&mut app);
    assert_eq!(fs::metadata("/proc/self/fd/0")?.len(), 0);
    app.action("sleepCard")?;
    assert!(card_enabled());
    app.action("close")?;
    let rows = W as usize * 1000;
    let page = sleep_frame(&mut app);
    assert!(page[..rows].iter().any(|&v| v < 50));
    assert!(page[rows..page.len() - rows].iter().any(|&v| v < 50));
    if let Ok(path) = std::env::var("FOLIO_TEST_CARD_PNG") {
        app.board.preview_png(&path)?;
    }
    app.show("edit");
    app.board.clear(0);
    let card = sleep_frame(&mut app);
    assert!(card[..rows].iter().all(|&v| v == BG));
    assert!(card[card.len() - rows..].iter().all(|&v| v == BG));
    assert!(card[rows..card.len() - rows].iter().any(|&v| v < 50));
    app.show("");
    app.import(Path::new("tests/Folio-One-Week.pdf"))?;
    assert!(app.pdf.is_some());
    let frame = sleep_frame(&mut app);
    assert!(frame[..rows].iter().any(|&v| v < 80));
    prepare_card(&mut app);
    Ok(())
}
