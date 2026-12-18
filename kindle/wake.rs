// The editor releases all input, restores the native UI and exits. A single
// powerd listener spans both sides of that handoff, even if the user wakes
// the Kindle before the editor has finished saving. No timer, power key,
// kernel resume or "active" reading on its own can authorize drawing.
use super::*;
use std::os::unix::fs::FileExt;

type Outcome<T> = Result<T, &'static str>;

// The main log is replaced at manual launch, so keep the single most
// recent result independently. No notebook contents or raw event payloads.
pub(super) fn report(reason: &str) {
    eprintln!("Power: {reason}");
    let line = format!(
        "Folio {} · {} · {reason}\n",
        env!("CARGO_PKG_VERSION"),
        crate::stamp()
    );
    if let Err(e) = crate::put(&crate::root().join("last-wake.log"), line.as_bytes()) {
        eprintln!("Power: cannot save wake result: {e}");
    }
}

pub(super) fn disabled_reason() -> Option<&'static str> {
    if stopping() {
        Some("stopping")
    } else if off() {
        Some("compatibility, safe or recovery mode")
    } else if !has("scribe") {
        Some("missing Scribe hardware probe")
    } else if !compatible() {
        Some("unsupported firmware")
    } else if Path::new("wake-resume-off").try_exists().unwrap_or(true) {
        Some("wake-resume-off")
    } else if !system("/var/local/system").is_dir() || pin() {
        Some("PIN enabled or policy unreadable")
    } else {
        None
    }
}

pub(super) fn may_resume() -> bool {
    disabled_reason().is_none()
}

fn policy() -> Outcome<()> {
    match disabled_reason() {
        Some(reason) => Err(reason),
        None => Ok(()),
    }
}

#[derive(PartialEq, Debug)]
enum Edges {
    None,
    Sleep,
    Wake,
    Pair,
}

// Read only this editor's private notice file. The file is fed directly by
// lipc so display.c and the USB watchdog can yield even if Rust is blocked.
fn edges(file: &fs::File) -> Outcome<Edges> {
    let mut buf = [0; 512];
    let n = file
        .read_at(&mut buf, 0)
        .map_err(|_| "power events unreadable")?;
    if n == buf.len() {
        return Err("too many power events");
    }
    let text = std::str::from_utf8(&buf[..n]).map_err(|_| "bad power event")?;
    let mut seen = Edges::None;
    for line in text.lines() {
        let mut fields = line.split_ascii_whitespace();
        let event = fields.next();
        if fields.any(|s| s.parse::<u32>().is_err()) {
            return Err("bad power event payload");
        }
        seen = match (seen, event) {
            (Edges::None, Some("goingToScreenSaver")) => Edges::Sleep,
            (Edges::Sleep, Some("outOfScreenSaver")) => Edges::Pair,
            (Edges::None, Some("outOfScreenSaver")) => Edges::Wake,
            _ => return Err("unexpected power event or another sleep"),
        };
    }
    Ok(seen)
}

fn asleep(state: Option<&str>) -> bool {
    matches!(state, Some("screenSaver" | "readyToSuspend" | "suspended"))
}

fn wait_for_wake(watcher: &mut Watcher, events: &fs::File) -> Outcome<Edges> {
    let start = Instant::now();
    let mut slept = false;
    let mut probe = start;
    let mut active_since = None;
    let mut last_pulse = start;
    loop {
        if stopping() || !watcher.alive() {
            return Err("power listener stopped");
        }
        if last_pulse.elapsed() >= ms(if cfg!(test) { 120 } else { 2000 }) {
            pulse();
            last_pulse = Instant::now();
        }
        let observed = edges(events)?;
        match observed {
            Edges::Pair => {
                eprintln!("Power: received ordered screensaver and wake events");
                return Ok(observed);
            }
            Edges::Wake if slept => {
                eprintln!("Power: wake event after confirmed native sleep");
                return Ok(observed);
            }
            Edges::Wake => return Err("wake without a preceding sleep"),
            Edges::Sleep | Edges::None => (),
        }
        // A button may arrive before the first notice. On firmware which
        // omits it, require a real sleeping state before accepting a wake.
        if !slept {
            if observed == Edges::Sleep
                || (has("power") && !has("verify") && asleep(power().as_deref()))
            {
                let source = if observed == Edges::Sleep {
                    "event"
                } else {
                    "button and powerd state"
                };
                eprintln!("Power: screensaver confirmed ({source}), waiting for wake");
                slept = true;
                probe = Instant::now();
            } else if start.elapsed() >= ms(if cfg!(test) { 250 } else { 3000 }) {
                return Err("no confirmed sleep");
            }
        } else if probe.elapsed() >= ms(if cfg!(test) { 200 } else { 5000 }) {
            // Background wakeups can briefly change powerd state. Wait for
            // the real event, but never reclaim Home much later if it was lost.
            if asleep(power().as_deref()) {
                active_since = None;
            } else if active_since.get_or_insert_with(Instant::now).elapsed()
                >= ms(if cfg!(test) { 150 } else { 4000 })
            {
                return Err("no wake event after power state changed");
            }
            probe = Instant::now();
        }
        // Only the in-memory session file is checked between probes. Linux
        // stops this loop during suspend. No alarms or powerd writes.
        thread::sleep(ms(if cfg!(test) {
            20
        } else if slept {
            250
        } else {
            80
        }));
    }
}

pub(super) fn rearm(old: &mut Watcher) -> Outcome<Watcher> {
    policy()?;
    let events = fs::File::open(lock().join("notice")).map_err(|_| "missing event file")?;
    let pair = wait_for_wake(old, &events)?;
    policy()?;
    // The old listener keeps its original open file even after unlink. Watch
    // both subscriptions through preflight so no intervening sleep is lost.
    for marker in [
        "sleep",
        "power",
        "notice",
        "alive",
        "released",
        "damage",
        "verify",
        "approved",
        "can-probe",
        "request",
        "permit",
        "quiet",
        "panel",
        "scribe",
    ] {
        clear(marker);
        if has(marker) {
            return Err("cannot reset previous editor state");
        }
    }
    let mut next = Watcher::start();
    let mut check = |watcher: &mut Watcher| -> Outcome<()> {
        if !old.alive() || !watcher.alive() {
            return Err("lost power listener while rearming");
        }
        if boundary() || watcher.event() || edges(&events)? != pair || pin() {
            return Err("new transition or PIN during wake");
        }
        Ok(())
    };

    // outOfScreenSaver is a request. Give powerd time to leave suspend,
    // then require fresh, stable active state before touching the panel.
    let start = Instant::now();
    let mut stable = None;
    loop {
        pulse();
        check(&mut next)?;
        let state = power();
        if state.as_deref() == Some("active") {
            if stable.get_or_insert_with(Instant::now).elapsed()
                >= ms(if cfg!(test) { 75 } else { 350 })
            {
                break;
            }
        } else {
            stable = None;
        }
        if start.elapsed() >= ms(if cfg!(test) { 2200 } else { 6000 }) {
            eprintln!(
                "Power: wake state {:?}",
                state.as_deref().unwrap_or("unreadable")
            );
            return Err("no stable active screen");
        }
        thread::sleep(ms(if cfg!(test) { 25 } else { 125 }));
    }
    check(&mut next)?;
    snapshot(true).ok_or("wake device check or panel capture failed")?;
    policy()?;
    if !next.active() {
        return Err("power changed after preflight");
    }
    check(&mut next)?;
    eprintln!("Power: wake confirmed, starting a fresh guarded editor");
    Ok(next)
}
