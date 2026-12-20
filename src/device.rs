use super::*;
extern "C" {
    fn folio_init(check_only: i32) -> i32;
    fn folio_ready();
    fn folio_drag_busy() -> i32;
    fn folio_request_refresh();
    fn folio_yielding() -> i32;
    fn folio_finish();
    fn folio_reset_pen() -> i32;
    fn folio_display(data: *const u8, x: i32, y: i32, w: i32, h: i32, fast: i32);
    fn folio_input(out: *mut i32, max_wait_ms: i32) -> i32;
}
pub fn request_refresh() {
    unsafe { folio_request_refresh() }
}
pub fn publish(gray: &[u8], r: Rect, mode: i32) {
    if gray.len() == (W * H) as usize {
        unsafe { folio_display(gray.as_ptr(), r.x, r.y, r.w, r.h, mode) }
    }
}
struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        unsafe { folio_finish() }
    }
}
pub fn reset_pen() -> R<()> {
    if unsafe { folio_reset_pen() } != 0 {
        return Err("Could not reset handwriting mode".into());
    }
    Ok(())
}
pub fn check() -> R<()> {
    let _guard = Guard;
    let rc = unsafe { folio_init(1) };
    if rc != 0 {
        return Err(format!("Display or input preflight failed ({rc})").into());
    }
    reserve_storage(0)?;
    eprintln!("Portrait display, pen, touch and storage checks passed");
    Ok(())
}
// Show a quick position preview for a run of +/- taps. Waiting for a
// brief pause avoids a stack of expensive full-detail redraws on the Scribe.
#[derive(Default)]
struct Zoom {
    requested: bool,
    settle: Option<Instant>,
}
impl Zoom {
    fn tick(&mut self, app: &mut App, now: Instant) {
        if self.settle.is_some_and(|at| now >= at) && !app.writing() {
            app.dirty = true;
        }
        if !self.requested && self.settle.is_none() {
            app.tick();
        }
    }
    fn redraw(&mut self, app: &mut App) {
        if std::mem::take(&mut self.requested) && app.preview_zoom() {
            self.settle = Some(Instant::now() + Duration::from_millis(160));
        } else {
            self.settle = None;
            app.repaint();
        }
    }
}
pub fn run() -> R<()> {
    let _guard = Guard;
    let rc = unsafe { folio_init(0) };
    if rc < 0 {
        return Err(
            format!("Scribe driver failed ({rc}). Use the original Scribe in portrait.").into(),
        );
    }
    // Reserve input before loading the library. The kernel releases both
    // descriptors on a crash, and Guard handles all ordinary error paths.
    let mut app = App::new()?;
    crate::resume::restore(&mut app);
    let mut beat = Instant::now();
    let mut last = Instant::now();
    let mut first = true;
    let mut next_drag = Instant::now();
    let mut counter = 0u64;
    let mut typed = 0u64;
    let mut total_us = 0u64;
    let mut slowest_us = 0u64;
    let alive = std::env::var_os("FOLIO_HEARTBEAT").map(PathBuf::from);
    let mut sleeping = false;
    let mut zoom = Zoom::default();
    while !app.quit {
        if first && unsafe { folio_yielding() } != 0 {
            sleeping = true;
            break;
        }
        zoom.tick(&mut app, Instant::now());
        // Coalesce only drag previews. Keep draining input so pen-up and
        // cancellation are immediate and always use the latest coordinates.
        let moving = app.dirty && (app.moving_lasso().is_some() || app.panning());
        let remaining = if moving {
            next_drag.saturating_duration_since(Instant::now())
        } else {
            Duration::ZERO
        };
        let mut wait_ms = 35;
        if !remaining.is_zero() {
            wait_ms = remaining.as_micros().div_ceil(1000) as i32;
        } else if moving && app.panning() && unsafe { folio_drag_busy() } != 0 {
            // Keep consuming the newest coordinates while E Ink catches up.
            wait_ms = 8;
        } else if app.dirty {
            // A long PDF layout or background job can span a power event.
            if unsafe { folio_yielding() } != 0 {
                sleeping = true;
                break;
            }
            let typing = app.menu == "edit" && app.entry.frame.is_some();
            let start = Instant::now();
            zoom.redraw(&mut app);
            next_drag = if moving {
                start + Duration::from_millis(25)
            } else {
                start
            };
            if typing {
                let us = start.elapsed().as_micros() as u64;
                typed += 1;
                total_us += us;
                slowest_us = slowest_us.max(us);
            }
        }
        if first {
            unsafe { folio_ready() }
            // The supervisor starts a new editor on every confirmed wake.
            // Queue work only after input and the first page are ready.
            app.sync_on_open();
        }
        if first || beat.elapsed() > Duration::from_secs(2) {
            if let Some(p) = &alive {
                counter += 1;
                fs::write(p, counter.to_string())?
            }
            beat = Instant::now();
            first = false;
        }
        if last.elapsed() > Duration::from_secs(900) {
            break;
        }
        // Drain ready motion packets before redrawing a drag or erasure.
        // End at every lift, so subsequent taps see the new hit map.
        let mut began = None;
        for n in 0..48 {
            let mut out = [0; 6];
            let event = unsafe { folio_input(out.as_mut_ptr(), if n == 0 { wait_ms } else { 0 }) };
            match event {
                0 => break,
                4 | 6 => {
                    sleeping = event == 6;
                    app.quit = true;
                    break;
                }
                5 => {
                    app.cancel_touch();
                    break;
                }
                1..=3 => (),
                _ => break,
            }
            last = Instant::now();
            let start = *began.get_or_insert(last);
            let zoom_key = event == 3
                && matches!(
                    app.drag.as_ref().and_then(|d| d.cmd.as_deref()),
                    Some("in" | "out")
                );
            let old_zoom = app.view.z;
            if let Err(e) = app.contact(
                ["", "down", "move", "up"][event as usize],
                [out[0] as f32 / K, out[1] as f32 / K, out[2] as f32 / 1000.],
                Some(out[5] as u32),
                out[3] != 0,
                out[4] != 0,
            ) {
                app.say(&e.to_string());
                break;
            }
            zoom.requested = zoom_key && app.view.z != old_zoom;
            if event == 3 || start.elapsed() >= Duration::from_millis(6) {
                break;
            }
        }
    }
    if let Some(avg) = total_us.checked_div(typed) {
        eprintln!("Keyboard redraws: {typed}, average {avg} us, maximum {slowest_us} us");
    }
    // A lock or screensaver needs the input devices immediately. Otherwise
    // keep them until the final save and the stock panel handoff are done.
    if sleeping {
        drop(_guard);
        let contact = app.sleep_contact();
        // Commit the vectors but defer rendering Obsidian previews until
        // wake. Exporting a large book here can miss the suspend window.
        app.changed = None;
        app.finish()?;
        contact?;
        crate::resume::save(&app);
        if !first {
            crate::resume::prepare_card(&mut app);
        }
        Ok(())
    } else {
        let result = app.finish();
        drop(_guard);
        result
    }
}

#[test]
fn zoom_burst_settles_and_yields_to_ink() -> R<()> {
    // Isolate the library and exercise the same feedback sequence as --device.
    const CHILD: &str = "FOLIO_ZOOM_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let tmp = std::env::temp_dir().join(format!("folio-zoom-{}", unique()));
        fs::create_dir(&tmp)?;
        let status = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "device::zoom_burst_settles_and_yields_to_ink",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env("FOLIO_ROOT", &tmp)
            .env_remove("FOLIO_PANEL")
            .status()?;
        fs::remove_dir_all(tmp)?;
        assert!(status.success());
        return Ok(());
    }
    let mut app = App::new()?;
    app.add_book(Book::new("Tests", "Zoom"))?;
    let mut zoom = Zoom::default();
    app.repaint();
    for _ in 0..4 {
        app.action("in")?;
        zoom.requested = true;
        zoom.redraw(&mut app);
        assert!(!app.dirty && app.pan.is_some());
        zoom.tick(&mut app, Instant::now());
        assert!(!app.dirty);
    }
    assert_eq!(app.view.z, 2.);
    zoom.tick(&mut app, Instant::now() + Duration::from_secs(1));
    assert!(app.dirty);
    zoom.redraw(&mut app);
    assert!(app.pan.is_none() && zoom.settle.is_none());
    app.action("in")?;
    zoom.requested = true;
    zoom.redraw(&mut app);
    app.contact("down", [300., 420., 0.6], None, false, false)?;
    assert!(app.pan.is_none());
    app.contact("up", [380., 420., 0.6], None, false, false)?;
    assert_eq!(app.b().items().len(), 1);
    let live = app.board.pix.data().to_vec();
    zoom.tick(&mut app, Instant::now() + Duration::from_secs(1));
    zoom.redraw(&mut app);
    assert_eq!(hash(&live), hash(app.board.pix.data()));
    app.finish()
}
