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
            app.view = snapshot.view;
            app.focus = snapshot.focus;
            eprintln!("Wake: restored notebook viewport");
        }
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
