// Protocol 2 USB bootstrap. This process never touches the framebuffer or
// pauses services. A signed runtime owns the entire inner session. Its
// heartbeat must come from the control loop, never from a timer thread.
use super::*;
use std::sync::atomic::AtomicU32;

pub(super) fn pulse() {
    static SEQUENCE: AtomicU32 = AtomicU32::new(1);
    let _ = fs::write(
        lock().join("runtime"),
        SEQUENCE.fetch_add(1, Ordering::Relaxed).to_string(),
    );
}

fn monitor(mut child: Child) -> bool {
    let mut last = Instant::now();
    let mut beat = String::new();
    let mut stop = None;
    let mut power_deadline = None;
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return s.success(),
            Err(_) => break,
            Ok(None) => (),
        }
        let next = read("runtime");
        if !next.is_empty() && next != beat {
            last = Instant::now();
            beat = next;
        }
        if stopping() && stop.is_none() {
            unsafe {
                libc::kill(child.id() as i32, libc::SIGTERM);
            }
            stop = Some(Instant::now());
        }
        // A hung supervisor must not leave input grabbed over a PIN prompt.
        // Start the grace period only while input might still be held.
        if boundary() && !has("released") && has("armed") {
            power_deadline.get_or_insert_with(Instant::now);
        } else {
            power_deadline = None;
        }
        // Allow bounded device probes, native recovery and the 5s wake
        // listener poll. Instant excludes time the Kindle is suspended.
        let timeout = if cfg!(test) {
            2200
        } else if beat.is_empty() {
            12000
        } else {
            20000
        };
        if last.elapsed() >= ms(timeout)
            || power_deadline
                .is_some_and(|t| t.elapsed() >= ms(if cfg!(test) { 400 } else { 2000 }))
            || stop.is_some_and(|t| t.elapsed() >= ms(3000))
        {
            eprintln!("Bootstrap: runtime unresponsive, returning to USB recovery");
            break;
        }
        thread::sleep(ms(if cfg!(test) { 30 } else { 500 }));
    }
    terminate(&mut child);
    false
}

pub fn launch() -> i32 {
    if !setup() || !crate::updates::runtime_updates() || has("owned") || has("armed") {
        return 1;
    }
    let safe = Path::new("safe-mode").try_exists().unwrap_or(true);
    let exe = if safe {
        eprintln!("Bootstrap: safe mode, bypassing all slots");
        PathBuf::from(APP)
    } else {
        crate::updates::select().unwrap_or_else(|| APP.into())
    };
    let mut cmd = Command::new(&exe);
    cmd.arg("--runtime-v1");
    if safe {
        cmd.env("FOLIO_SAFE_MODE", "1").env("FOLIO_RECOVER", "1");
    }
    eprintln!("Bootstrap: starting {}", exe.display());
    let ok = !stopping()
        && match spawn(cmd) {
            Ok(child) => monitor(child),
            Err(e) => {
                eprintln!("Bootstrap: could not start runtime: {e}");
                false
            }
        };
    // A sleep/PIN handoff may be a successful exit, but cannot confirm a
    // trial. Require real editor progress plus the normal release handshake.
    let needs_recovery = has("armed") || has("owned") || has("pen-on");
    let runtime_fault = !stopping() && (needs_recovery || read("runtime").is_empty());
    let restored = ok && !needs_recovery;
    // Release UI ownership before attempting any storage writes. The shell
    // checks the markers and retries independently if this process dies.
    if needs_recovery {
        eprintln!("Bootstrap: invoking USB recovery");
        if command(APP, &["--recover-ui"], 7500).is_none() {
            return 1;
        }
    }
    let clean = restored
        && !boundary()
        && !read("alive").is_empty()
        && !has("panel")
        && has("finished")
        && has("request")
        && has("permit")
        && has("released");
    if !safe {
        crate::updates::finish_session(clean, &exe, runtime_fault);
    }
    eprintln!("Bootstrap: restored={restored} clean={clean}");
    i32::from(!restored || runtime_fault)
}
