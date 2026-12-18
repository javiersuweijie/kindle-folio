// Win32 owns the message loop. The same Rust editor as Kindle and Mac owns
// the document, layout, pixels, pressure dynamics and hit testing.
#[cfg(not(target_arch = "x86_64"))]
compile_error!("Windows releases require the x86_64 target.");

use super::*;
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;

extern "C" {
    fn folio_window(app: *mut c_void, folder: *const u16, smoke: i32) -> i32;
    fn folio_present(gray: *const u8, x: i32, y: i32, w: i32, h: i32);
    fn folio_alert(message: *const u16);
    fn folio_open(target: *const u16) -> i32;
    fn folio_online() -> i32;
    fn folio_available(folder: *const u16, bytes: *mut u64) -> i32;
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .expect("LOCALAPPDATA was checked at startup")
        .join("Folio")
}
fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}
pub fn alert(message: &str) {
    let text: Vec<_> = message.encode_utf16().chain([0]).collect();
    unsafe { folio_alert(text.as_ptr()) }
}
pub fn browse(url: &str) -> R<()> {
    let url = url::Url::parse(url)?;
    if !matches!(url.scheme(), "https" | "http") || url.host().is_none() {
        return Err("Open only web links".into());
    }
    let text: Vec<_> = url.as_str().encode_utf16().chain([0]).collect();
    if unsafe { folio_open(text.as_ptr()) } == 0 {
        return Err("Unable to open this URL".into());
    }
    Ok(())
}
pub fn connected() -> bool {
    unsafe { folio_online() != 0 }
}
pub fn free_space(folder: &Path) -> R<u64> {
    let mut bytes = 0;
    if unsafe { folio_available(wide(folder).as_ptr(), &mut bytes) } == 0 {
        return Err("Could not check free space".into());
    }
    Ok(bytes)
}
pub fn publish(gray: &[u8], width: i32, height: i32, r: Rect) {
    if (width, height) == (W, H) && gray.len() == (W * H) as usize {
        // The host copies just these rows before returning.
        unsafe { folio_present(gray.as_ptr(), r.x, r.y, r.w, r.h) }
    }
}

#[repr(C)]
struct Event {
    kind: i32,
    x: i32,
    y: i32,
    flags: u32,
    time: u32,
    pressure: f32,
    text: *const u16,
    len: u32,
}

fn event(app: &mut App, e: &Event) -> R<()> {
    match e.kind {
        0 => app.tick(),
        1..=3 => app.contact(
            ["down", "move", "up"][(e.kind - 1) as usize],
            [e.x as f32 / K, e.y as f32 / K, e.pressure],
            Some(e.time),
            e.flags == 1,
            e.flags == 2,
        )?,
        4 => app.key(e.x as u32, e.flags)?,
        5 | 6 if !e.text.is_null() && e.len <= 256000 => {
            // Text belongs to the synchronous Win32 call, including IME commits.
            let s =
                String::from_utf16(unsafe { std::slice::from_raw_parts(e.text, e.len as usize) })?;
            if e.kind == 5 {
                app.paste_text(&s.replace("\r\n", "\n"))?;
            } else if !app.writing() {
                app.input(&format!("import {s}"))?;
            }
        }
        7 if !app.writing() => app.action("library")?,
        8 if !app.writing() => app.action("sync")?,
        9 if !app.writing() => app.update_action("open")?,
        10 => app.sync_on_open(),
        _ => {}
    }
    Ok(())
}

// The C dispatcher serializes calls on the window thread, suppresses nested
// calls and clears its pointer before folio_window returns.
#[no_mangle]
unsafe extern "C" fn folio_dispatch(app: *mut c_void, e: *const Event) -> i32 {
    let app = &mut *app.cast::<App>();
    if let Err(err) = event(app, &*e) {
        app.say(&err.to_string());
    }
    if app.dirty {
        app.repaint();
    }
    i32::from(app.menu == "edit") | (i32::from(app.quit) << 1)
}

fn session(smoke: bool) -> R<()> {
    let mut app = Box::new(App::new()?);
    let folder = wide(&root());
    let status = unsafe {
        folio_window(
            (&mut *app as *mut App).cast(),
            folder.as_ptr(),
            smoke.into(),
        )
    };
    app.finish()?;
    if status == 0 {
        return Err("Could not display the notebook window".into());
    }
    Ok(())
}

pub fn run(args: &[String]) -> R<()> {
    if args.get(1).is_some_and(|s| s == "--script") {
        let mut app = App::new()?;
        for line in std::io::stdin().lines() {
            app.tick();
            if app.dirty {
                app.repaint();
            }
            // Treat recoverable input errors like the window and Unix host.
            if let Err(error) = app.input(&line?) {
                app.say(&error.to_string());
                eprintln!("{error}");
            }
            if app.quit {
                break;
            }
        }
        return app.finish();
    }
    let smoke = args.iter().any(|s| s == "--smoke-test");
    // A slot is started by the bundled executable, which holds the library
    // lock for its lifetime. Never attempt to overwrite a running PE image.
    if args.get(1).is_some_and(|s| s == "--slot") {
        return session(smoke);
    }
    fs::create_dir_all(root())?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root().join(".desktop.lock"))?;
    lock.try_lock()
        .map_err(|_| "This Folio library is already open.")?;
    if let Some(file) = updates::select() {
        let mut child = Command::new(&file);
        child.arg("--slot");
        if smoke {
            child.arg("--smoke-test");
        }
        let ok = child.status().is_ok_and(|status| status.success());
        updates::complete(ok, &file);
        if ok {
            return Ok(());
        }
        // The previous editor remains active on a failed trial. Keep the
        // bundled editor available even if Windows refused to launch a slot.
        if !smoke {
            alert("The updated editor stopped. Opening the bundled version.");
        }
    }
    let result = session(smoke);
    updates::complete(result.is_ok(), &std::env::current_exe()?);
    result
}

#[test]
fn windows_paths_keep_vault_names_portable() {
    for name in ["CON", "nul.md", "Com1.txt", "LPT².pdf"] {
        assert!(!dav::safe(name));
        assert!(dav::safe(&store::slug(name)));
    }
    assert!(dav::safe("工作笔记.md"));
    assert!(dav::safe("Computer.md"));
}
