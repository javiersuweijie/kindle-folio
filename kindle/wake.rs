// The editor releases all input and exits. The supervisor keeps ownership of
// verified renderers only during an eligible, monitored sleeping screen. A single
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

pub(super) fn disabled_reason(scribe: bool, supported: bool) -> Option<&'static str> {
    if stopping() {
        Some("stopping")
    } else if off() {
        Some("compatibility, safe or recovery mode")
    } else if !scribe {
        Some("missing Scribe hardware probe")
    } else if !supported {
        Some("unsupported firmware")
    } else if Path::new("wake-resume-off").try_exists().unwrap_or(true) {
        Some("wake-resume-off")
    } else if !system("/var/local/system").is_dir() || pin() {
        Some("PIN enabled or policy unreadable")
    } else {
        None
    }
}

pub(super) fn current_reason() -> Option<&'static str> {
    disabled_reason(has("scribe"), firmware_supported(&firmware()))
}

pub(super) fn may_resume() -> bool {
    current_reason().is_none()
}

fn policy() -> Outcome<()> {
    match current_reason() {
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

fn wait_for_wake(
    watcher: &mut Watcher,
    events: &fs::File,
    card: Option<fs::File>,
    guard: &mut Ledger,
) -> Outcome<Edges> {
    let start = Instant::now();
    let mut slept = false;
    let mut sleep_at = None;
    let mut frame = card;
    let mut checks = 0;
    let mut showing = false;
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
            } else {
                frame = None;
                if !guard.restore() {
                    return Err("renderer recovery failed");
                }
                if active_since.get_or_insert_with(Instant::now).elapsed()
                    >= ms(if cfg!(test) { 150 } else { 4000 })
                {
                    return Err("no wake event after power state changed");
                }
            }
            probe = Instant::now();
        }
        // Keep the same renderer ledger through a confirmed, unlocked
        // sleep, as long as a verified Folio frame is actually on display.
        // A wake event, policy change or failed preflight always wins.
        if guard.changed()
            && (!may_resume()
                || !crate::resume::card_enabled()
                || (boot_delta() - watcher.boot).abs() > 200)
        {
            frame = None;
            if !guard.restore() {
                return Err("renderer recovery failed");
            }
        }
        if let Some(card) = frame.as_ref().filter(|_| slept) {
            let elapsed = sleep_at.get_or_insert_with(Instant::now).elapsed();
            let timing = if cfg!(test) {
                [40, 155, 310]
            } else {
                [50, 550, 1550]
            };
            if elapsed >= ms(timing[checks]) {
                let retry = checks > 0;
                match present_card(watcher, events, card, retry) {
                    Ok(changed) => {
                        showing = true;
                        if changed {
                            eprintln!(
                                "Sleep: {} Sleeping card",
                                if retry { "repaired" } else { "submitted" }
                            );
                        }
                        checks += 1;
                        if checks == timing.len() {
                            frame = None
                        }
                    }
                    Err("still active")
                        if !retry && elapsed < ms(if cfg!(test) { 140 } else { 850 }) => {}
                    Err(why) => {
                        frame = None;
                        showing = false;
                        if !guard.restore() {
                            return Err("renderer recovery failed");
                        }
                        eprintln!("Sleep: keeping native screen ({why})");
                    }
                }
            }
        }
        if !showing && frame.is_none() && guard.changed() && !guard.restore() {
            return Err("renderer recovery failed");
        }
        // Linux stops this loop during suspend. No wake alarms or
        // powerd writes. Once the two checks are done, drop the frame.
        thread::sleep(ms(if cfg!(test) {
            20
        } else if frame.is_some() && checks == 0 {
            55
        } else if slept {
            250
        } else {
            80
        }));
    }
}

pub(super) fn rearm(old: &mut Watcher, mut handoff: Handoff) -> Outcome<Watcher> {
    let result: Outcome<_> = (|| {
        policy()?;
        let events = fs::File::open(lock().join("notice")).map_err(|_| "missing event file")?;
        let pair = wait_for_wake(old, &events, handoff.card, &mut handoff.guard)?;
        Ok((events, pair))
    })();
    // Even early wake, malformed input, or a dead listener takes this path.
    if !handoff.guard.restore() {
        return Err("native UI restoration failed");
    }
    let (events, pair) = result?;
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

// The editor's otherwise unused stdin carries an anonymous file descriptor.
// No new files in the USB bootstrap's session directory, even on SIGKILL.
// memfd allocates no page storage until the editor has released its inputs.
pub(super) fn card_input(cmd: &mut Command, card: &mut Option<fs::File>) -> Stdio {
    use std::os::fd::FromRawFd;
    let fd = unsafe { libc::memfd_create(c"folio-sleep".as_ptr(), libc::MFD_CLOEXEC) };
    if fd >= 0 {
        // SAFETY: memfd_create returned a fresh, owned descriptor.
        let file = unsafe { fs::File::from_raw_fd(fd) };
        if let Ok(input) = file.try_clone() {
            cmd.env("FOLIO_SLEEP_CARD", "1");
            *card = Some(file);
            return input.into();
        }
    }
    eprintln!("Sleep: anonymous frame storage unavailable");
    Stdio::null()
}

pub(super) fn standard_screen() -> Outcome<()> {
    // A missing, truncated or ad-supported module list only vetoes the card.
    let modules = command("lipc-get-prop", &["-s", "com.lab126.blanket", "load"], 450)
        .ok_or("Blanket unavailable")?;
    if modules.len() >= 1024 || modules.contains("ad_screensaver") {
        return Err("truncated or ad-supported screensaver list");
    }
    if !modules
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|name| name == "screensaver")
    {
        return Err("standard screensaver unconfirmed");
    }
    Ok(())
}

pub(super) fn complete(frame: Option<&fs::File>) -> bool {
    frame
        .and_then(|f| f.metadata().ok())
        .is_some_and(|m| m.len() == (crate::W * crate::H) as u64)
}
fn present_card(
    watcher: &mut Watcher,
    events: &fs::File,
    frame: &fs::File,
    check: bool,
) -> Outcome<bool> {
    const SIZE: usize = (crate::W * crate::H) as usize;
    if !crate::resume::card_enabled() {
        return Err("sleep card disabled");
    }
    if !complete(Some(frame)) {
        return Err("incomplete sleep frame");
    }
    let button = match edges(events)? {
        Edges::Sleep => false,
        Edges::None if read("power") == "button" && !has("verify") => true,
        _ => return Err("no sleep event or physical button"),
    };
    let mut eligible = || -> Outcome<()> {
        policy()?;
        if !watcher.alive()
            || !has("released")
            || has("pen-on")
            || has("request")
            || !crate::resume::card_enabled()
            || (boot_delta() - watcher.boot).abs() > 200
            || edges(events)? != if button { Edges::None } else { Edges::Sleep }
        {
            return Err("power transition");
        }
        Ok(())
    };
    eligible()?;
    standard_screen()?;
    let mut bytes = vec![0; SIZE];
    frame
        .read_exact_at(&mut bytes, 0)
        .map_err(|_| "frame read failed")?;
    match power().as_deref() {
        Some("screenSaver") => (),
        Some("active") => return Err("still active"),
        _ => return Err("not in screensaver state"),
    }
    eligible()?;
    #[cfg(test)]
    {
        if check && fs::read(system("/dev/fb0")).ok().as_deref() == Some(&bytes) {
            return Ok(false);
        }
        fs::write(system("/dev/fb0"), bytes).map_err(|_| "test display failed")?;
        Ok(true)
    }
    #[cfg(not(test))]
    {
        use std::os::fd::AsRawFd;
        extern "C" {
            fn folio_sleep_card(
                data: *const u8,
                len: usize,
                notice: i32,
                boot: i64,
                button: i32,
                check: i32,
            ) -> i32;
        }
        // Both the complete 8-bit image and listener fd live through the call.
        match unsafe {
            folio_sleep_card(
                bytes.as_ptr(),
                bytes.len(),
                events.as_raw_fd(),
                watcher.boot,
                button.into(),
                check.into(),
            )
        } {
            0 => Ok(true),
            1 => Ok(false),
            _ => Err("display unavailable or transition changed"),
        }
    }
}
