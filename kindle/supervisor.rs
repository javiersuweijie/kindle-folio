// Kindle only. The editor never signals a native renderer. Its parent owns
// every temporary change, and session.sh can replay this ledger if the
// parent itself dies. All runtime coordination is on /tmp, away from USB.
use std::{
    fs,
    io::{self, Read},
    os::unix::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

#[path = "bootstrap.rs"]
mod bootstrap;
#[path = "wake.rs"]
mod wake;
pub use bootstrap::launch;
use bootstrap::pulse;
use wake::{may_resume, rearm};

const APP: &str = "./native-v2/folio";
const OFF: &str = "ui-suspension-off";
const POWER: &str = "com.lab126.powerd";
const PILLOW: &str = "com.lab126.pillow";
const SWITCH: &str = "disableEnablePillow";
const BARS: [&str; 2] = ["statusbar", "chromebar"];
static END: AtomicBool = AtomicBool::new(false);
extern "C" fn interrupted(_: i32) {
    END.store(true, Ordering::Relaxed);
}
fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
fn lock() -> &'static Path {
    #[cfg(test)]
    return Path::new("session");
    #[cfg(not(test))]
    Path::new("/tmp/folio-v2-session")
}
fn system(path: &str) -> PathBuf {
    #[cfg(test)]
    return Path::new("sys").join(path.trim_start_matches('/'));
    #[cfg(not(test))]
    PathBuf::from(path)
}
fn setup() -> bool {
    #[cfg(not(test))]
    {
        if std::env::var_os("FOLIO_SESSION").as_deref() != Some(lock().as_os_str()) {
            return false;
        }
        std::env::set_var("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
    }
    if !fs::symlink_metadata(lock())
        .is_ok_and(|s| s.is_dir() && s.mode() & 0o077 == 0 && s.uid() == unsafe { libc::geteuid() })
    {
        return false;
    }
    for sig in [libc::SIGINT, libc::SIGHUP, libc::SIGTERM] {
        if unsafe { libc::signal(sig, interrupted as *const () as libc::sighandler_t) }
            == libc::SIG_ERR
        {
            return false;
        }
    }
    true
}
fn mark(name: &str) -> bool {
    fs::write(lock().join(name), b"1").is_ok()
}
fn has(name: &str) -> bool {
    lock().join(name).is_file()
}
fn clear(name: &str) {
    let _ = fs::remove_file(lock().join(name));
}
fn read(name: &str) -> String {
    fs::read_to_string(lock().join(name)).unwrap_or_default()
}
fn stopping() -> bool {
    END.load(Ordering::Relaxed) || unsafe { libc::getppid() } == 1
}
fn pin() -> bool {
    system("/var/local/system/userpasswdenabled")
        .try_exists()
        .unwrap_or(true)
}
// Keep the numeric firmware token separate from the Bellatrix3 hardware
// probe. Never log the full file or accept a build number as a fallback.
fn parse_firmware(text: &str) -> Option<&str> {
    let version = text
        .split_ascii_whitespace()
        .find(|s| s.as_bytes()[0].is_ascii_digit())?;
    (version.len() <= 48
        && version.contains('.')
        && version
            .split('.')
            .all(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())))
    .then_some(version)
}
fn firmware() -> String {
    match fs::read_to_string(system("/etc/prettyversion.txt")) {
        Ok(text) => parse_firmware(&text).unwrap_or("unrecognized").to_owned(),
        Err(_) => "unreadable".to_owned(),
    }
}
fn firmware_supported(version: &str) -> bool {
    // Only this 5.20 build is under test. Keep other new firmware conservative.
    version == "5.20.2.0.1"
        || matches!(
            version.strip_prefix("5.").and_then(|v| v.split('.').next()),
            Some("16" | "17" | "18" | "19")
        )
}

#[test]
fn scribe_firmware_policy() {
    for version in ["5.16", "5.17.0", "5.18.2", "5.19.4.0.1", "5.20.2.0.1"] {
        let pretty = format!("Kindle {version} (123456789)\n");
        assert_eq!(parse_firmware(&pretty), Some(version));
        assert!(firmware_supported(version));
    }
    for raw in [
        "",
        "Kindle 5.20.2.0.1-dev",
        "5.19.",
        "5.19..1",
        "Kindle 5.20.2.0.10",
        "5.20",
        "5.20.2",
        "5.20.2.0.1.0",
        "5.20.2.0.2",
        "5.21.0 5.19.1",
        "6.0",
    ] {
        assert!(
            !parse_firmware(raw).is_some_and(firmware_supported),
            "{raw}"
        );
    }
}
fn off() -> bool {
    crate::updates::safe_mode()
        || Path::new(OFF).try_exists().unwrap_or(true)
        || std::env::var_os("FOLIO_RECOVER").is_some()
}
// PDEATHSIG is armed before exec, so a parent crash during startup also
// releases input. Never run a service command through a shell.
fn spawn(c: Command) -> io::Result<Child> {
    spawn_with_input(c, Stdio::null())
}
fn spawn_with_input(mut c: Command, input: Stdio) -> io::Result<Child> {
    let parent = unsafe { libc::getpid() };
    unsafe {
        c.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 || libc::getppid() != parent
            {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
    c.stdin(input).spawn()
}
fn terminate(child: &mut Child) {
    if child.try_wait().ok().flatten().is_some() {
        return;
    }
    let _ = child.kill();
    for _ in 0..30 {
        if child.try_wait().ok().flatten().is_some() {
            return;
        }
        thread::sleep(ms(10));
    }
    eprintln!("Supervisor: child {} did not exit after kill", child.id());
}
// Bound every external command, including the calls used during rollback.
// Responses are short and read nonblocking, even if a helper leaked stdout.
fn command(program: &str, args: &[&str], limit: u64) -> Option<String> {
    use std::os::fd::AsRawFd;
    let mut c = Command::new(program);
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = spawn(c).ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if start.elapsed() < ms(limit) => thread::sleep(ms(10)),
            _ => {
                eprintln!("Supervisor: {program} timed out or failed");
                terminate(&mut child);
                return None;
            }
        }
    }
    let pipe = child.stdout.take()?;
    if unsafe { libc::fcntl(pipe.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
        return None;
    }
    let mut result = String::new();
    pipe.take(1024).read_to_string(&mut result).ok()?;
    Some(result.trim().to_owned())
}
fn power() -> Option<String> {
    let raw = command("lipc-get-prop", &["-s", POWER, "state"], 800)?;
    // Some builds quote string properties. Never treat an unrecognized
    // value as evidence that the device is awake.
    let state = raw
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(&raw)
        .trim();
    ["active", "screenSaver", "readyToSuspend", "suspended"]
        .into_iter()
        .find(|v| v.eq_ignore_ascii_case(state))
        .map(str::to_owned)
        .or_else(|| (!raw.is_empty()).then(|| "unknown".to_owned()))
}
fn pillow() -> Option<bool> {
    match command("lipc-get-prop", &["-s", PILLOW, SWITCH], 500)?.as_str() {
        "enable" | "enabled" => Some(true),
        "disable" | "disabled" => Some(false),
        _ => None,
    }
}
fn switch(value: &str) -> bool {
    command("lipc-set-prop", &[PILLOW, SWITCH, value], 600).is_some()
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Renderer {
    name: String,
    pid: i32,
    start: u64,
    dev: u64,
    ino: u64,
}
fn observe(name: &str, pid: i32) -> Option<(Renderer, char)> {
    if pid <= 1 || !(name == "awesome" || BARS.contains(&name)) {
        return None;
    }
    let dir = PathBuf::from(format!("/proc/{pid}"));
    let exe = fs::read_link(dir.join("exe")).ok()?;
    if exe.file_name()?.to_str()? != name {
        return None;
    }
    let meta = fs::metadata(dir.join("exe")).ok()?;
    let on_disk = fs::metadata(&exe).ok()?;
    if meta.dev() != on_disk.dev() || meta.ino() != on_disk.ino() {
        return None;
    }
    #[cfg(not(test))]
    if meta.uid() != 0
        || meta.mode() & 0o022 != 0
        || !(exe.starts_with("/usr/bin")
            || exe.starts_with("/usr/sbin")
            || exe.starts_with("/opt/amazon"))
    {
        return None;
    }
    #[cfg(test)]
    if exe.parent()? != std::env::current_dir().ok()?.join("bin") {
        return None;
    }
    let stat = fs::read_to_string(dir.join("stat")).ok()?;
    let mut fields = stat
        .strip_prefix(&format!("{pid} ({name}) "))?
        .split_ascii_whitespace();
    let state = fields.next()?.chars().next()?;
    let start = fields.nth(18)?.parse().ok()?; // proc pid stat, field 22
    Some((
        Renderer {
            name: name.into(),
            pid,
            start,
            dev: meta.dev(),
            ino: meta.ino(),
        },
        state,
    ))
}
impl Renderer {
    fn state(&self) -> Option<char> {
        observe(&self.name, self.pid)
            .filter(|(new, _)| new == self)
            .map(|v| v.1)
    }
    // A pidfd pins the task while we re-check the executable and start
    // time. Older Kindle kernels return ENOSYS. There the final identity
    // check and kill have to be adjacent, as in a traditional supervisor.
    fn signal(&self, sig: i32) -> bool {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, self.pid, 0u32) };
        let handle = if fd >= 0 {
            Some(unsafe { OwnedFd::from_raw_fd(fd as i32) })
        } else if io::Error::last_os_error().raw_os_error() == Some(libc::ENOSYS) {
            None
        } else {
            return false;
        };
        if sig == libc::SIGSTOP {
            let status =
                fs::read_to_string(format!("/proc/{}/status", self.pid)).unwrap_or_default();
            if !status.lines().any(|s| {
                s.strip_prefix("TracerPid:")
                    .is_some_and(|v| v.trim() == "0")
            }) {
                return false;
            }
        }
        match (sig, self.state()) {
            (libc::SIGSTOP, Some('R' | 'S')) | (libc::SIGCONT, Some('T' | 'D')) => (),
            _ => return false,
        }
        if let Some(h) = handle {
            unsafe {
                libc::syscall(
                    libc::SYS_pidfd_send_signal,
                    h.as_raw_fd(),
                    sig,
                    std::ptr::null::<libc::siginfo_t>(),
                    0u32,
                ) == 0
            }
        } else {
            unsafe { libc::kill(self.pid, sig) == 0 }
        }
    }
    fn wait_stopped(&self) -> bool {
        for _ in 0..20 {
            if self.state() == Some('T') {
                return true;
            }
            thread::sleep(ms(5));
        }
        false
    }
    fn resume(&self) -> bool {
        match self.state() {
            // A sent STOP can be pending on a task in kernel I/O.
            Some('T' | 'D') => {
                if !self.signal(libc::SIGCONT) {
                    return false;
                }
                for _ in 0..20 {
                    if self.state() != Some('T') {
                        return true;
                    }
                    thread::sleep(ms(5));
                }
                false
            }
            None if Path::new(&format!("/proc/{}", self.pid)).exists() => {
                // A replaced PID must never be given a signal.
                eprintln!(
                    "Recovery: {} pid {} identity no longer verified, no signal",
                    self.name, self.pid
                );
                true
            }
            _ => true,
        }
    }
}
fn bar(name: &str) -> Option<Renderer> {
    if !system(&format!("/etc/upstart/{name}.conf")).is_file() {
        return None;
    }
    let line = command("initctl", &["status", name], 500)?;
    let pid = line
        .strip_prefix(&format!("{name} start/running, process "))?
        .parse()
        .ok()?;
    let (r, state) = observe(name, pid)?;
    eprintln!("UI probe: {name} pid {pid} state {state}");
    matches!(state, 'S' | 'R').then_some(r)
}
fn awesome() -> Option<Renderer> {
    let mut found = None;
    for item in fs::read_dir("/proc").ok()? {
        let item = item.ok()?;
        let Ok(pid) = item.file_name().to_string_lossy().parse::<i32>() else {
            continue;
        };
        if fs::read_to_string(item.path().join("comm")).is_ok_and(|s| s.trim() == "awesome") {
            if found.is_some() {
                return None;
            }
            let (r, state) = observe("awesome", pid)?;
            eprintln!("UI probe: awesome pid {pid} state {state}");
            if !matches!(state, 'R' | 'S') {
                return None;
            }
            found = Some(r);
        }
    }
    found
}

// The ledger is written *before* each operation. A failed signal removes
// the intent. Only a previously enabled, readable Pillow can enter it.
// A .tmp rename keeps the outer rescue process from seeing half a record.
#[derive(Default)]
struct Ledger {
    pillow: bool,
    renderers: Vec<Renderer>,
}
impl Ledger {
    fn save(&self) -> io::Result<()> {
        let mut text = String::new();
        if self.pillow {
            text.push_str("pillow\n");
        }
        for r in &self.renderers {
            text.push_str(&format!(
                "{} {} {} {} {}\n",
                r.name, r.pid, r.start, r.dev, r.ino
            ));
        }
        fs::write(lock().join("next"), text)?;
        fs::rename(lock().join("next"), lock().join("owned"))
    }
    fn load() -> Option<Self> {
        let mut ledger = Self::default();
        let text = fs::read_to_string(lock().join("owned")).ok()?;
        for line in text.lines() {
            if line == "pillow" {
                ledger.pillow = true;
                continue;
            }
            let mut f = line.split_ascii_whitespace();
            let name = f.next()?;
            if name != "awesome" && !BARS.contains(&name) {
                return None;
            }
            let r = Renderer {
                name: name.into(),
                pid: f.next()?.parse().ok()?,
                start: f.next()?.parse().ok()?,
                dev: f.next()?.parse().ok()?,
                ino: f.next()?.parse().ok()?,
            };
            if f.next().is_some() || r.pid <= 1 || ledger.renderers.len() >= 3 {
                return None;
            }
            ledger.renderers.push(r);
        }
        Some(ledger)
    }
    fn changed(&self) -> bool {
        self.pillow || !self.renderers.is_empty()
    }
    fn suspend(&mut self, r: Renderer) -> bool {
        eprintln!("UI: preparing {} pid {} start {}", r.name, r.pid, r.start);
        self.renderers.push(r);
        if self.save().is_err()
            || boundary()
            || !self.renderers.last().unwrap().signal(libc::SIGSTOP)
        {
            self.renderers.pop();
            let _ = self.save();
            return false;
        }
        let target = self.renderers.last().unwrap();
        if !target.wait_stopped() {
            return false;
        }
        eprintln!("UI: paused {} pid {}", target.name, target.pid);
        true
    }
    fn prepare(&mut self) -> bool {
        if !pin() {
            match pillow() {
                Some(true) => {
                    self.pillow = true;
                    if self.save().is_err() || boundary() {
                        self.pillow = false;
                        let _ = self.save();
                        return false;
                    }
                    let set = switch("disable");
                    let state = pillow();
                    if state == Some(true) {
                        self.pillow = false;
                        let _ = self.save();
                    }
                    if !set || state != Some(false) {
                        return false;
                    }
                    eprintln!("UI: Pillow enabled at entry, now disabled and verified");
                }
                Some(false) => eprintln!("UI: Pillow already disabled, skipped"),
                None => eprintln!("UI: no reliable Pillow readback, skipped"),
            }
        } else {
            eprintln!("UI: native PIN policy, leaving Pillow and Awesome running");
        }
        for name in BARS {
            if boundary() {
                return false;
            }
            if let Some(r) = bar(name) {
                if !self.suspend(r) {
                    return false;
                }
            } else {
                eprintln!("UI: {name} missing, inactive or unverified, skipped");
            }
        }
        true
    }
    fn restore(&mut self) -> bool {
        clear("quiet");
        for _ in 0..3 {
            if !self.changed() {
                break;
            }
            // Resume the window manager first, followed by the bars and Pillow.
            self.renderers.reverse();
            self.renderers.retain(|r| {
                let ok = r.resume();
                eprintln!(
                    "Recovery: {} pid {} {}",
                    r.name,
                    r.pid,
                    if ok { "released or gone" } else { "will retry" }
                );
                !ok
            });
            self.renderers.reverse();
            if self.pillow {
                if pillow() == Some(true) || (switch("enable") && pillow() == Some(true)) {
                    self.pillow = false;
                    eprintln!("Recovery: Pillow enabled");
                } else {
                    eprintln!("Recovery: Pillow enable unconfirmed, retrying");
                }
            }
            if self.save().is_err() {
                eprintln!("Recovery: could not update ledger");
            }
            if self.changed() {
                thread::sleep(ms(80));
            }
        }
        if !self.changed() {
            clear("owned");
            true
        } else {
            false
        }
    }
}
fn boundary() -> bool {
    stopping()
        || has("power")
        || has("sleep")
        || fs::metadata(lock().join("notice")).is_ok_and(|m| m.len() != 0)
}
fn yield_screen() {
    clear("permit");
    clear("quiet");
    let _ = fs::write(lock().join("sleep"), b"goingToScreenSaver\n");
    clear("panel");
}
fn boot_delta() -> i64 {
    #[allow(clippy::unnecessary_cast)] // time_t and long differ on ARMv7
    fn clock(kind: libc::clockid_t) -> i64 {
        let mut t = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        if unsafe { libc::clock_gettime(kind, &mut t) } != 0 {
            return 0;
        }
        (t.tv_sec as i64) * 1000 + (t.tv_nsec as i64) / 1_000_000
    }
    clock(libc::CLOCK_BOOTTIME) - clock(libc::CLOCK_MONOTONIC)
}
struct Watcher {
    child: Option<Child>,
    boot: i64,
}
impl Watcher {
    fn start() -> Self {
        let boot = boot_delta();
        let child = fs::File::create(lock().join("notice")).ok().and_then(|f| {
            let mut c = Command::new("lipc-wait-event");
            // Register BOTH edges before taking the screen. Keep the same
            // subscription alive through editor shutdown and native sleep.
            c.args([
                "-m",
                "-s",
                "0",
                POWER,
                "goingToScreenSaver,outOfScreenSaver",
            ])
            .stdout(f)
            .stderr(Stdio::null());
            spawn(c).ok()
        });
        Self { child, boot }
    }
    fn alive(&mut self) -> bool {
        self.child
            .as_mut()
            .is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }
    fn event(&self) -> bool {
        (boot_delta() - self.boot).abs() > 200
            || has("power")
            || has("sleep")
            || fs::metadata(lock().join("notice")).is_ok_and(|m| {
                m.len() != 0
                    && matches!(
                        read("notice").split_ascii_whitespace().next(),
                        Some("goingToScreenSaver" | "outOfScreenSaver")
                    )
            })
    }
    fn active(&self) -> bool {
        power().as_deref() == Some("active") && !self.event()
    }
}
impl Drop for Watcher {
    fn drop(&mut self) {
        if let Some(c) = &mut self.child {
            terminate(c);
        }
    }
}
fn reset_pen() {
    if has("pen-on") && command(&runtime().to_string_lossy(), &["--reset-pen"], 900).is_some() {
        clear("pen-on");
        eprintln!("Recovery: reset hardware pen mode");
    }
}
pub fn emergency() -> i32 {
    if !setup() {
        return 1;
    }
    // A dead supervisor cannot attest to a fresh unlock. Do not repaint.
    yield_screen();
    if has("owned") {
        let Some(mut ledger) = Ledger::load() else {
            return 1;
        };
        if !ledger.restore() {
            return 1;
        }
    }
    reset_pen();
    if has("pen-on") {
        return 1;
    }
    clear("armed");
    0
}
#[cfg(not(test))]
const LIMITS: (u64, u64, u64) = (40_000, 15_000, 250);
#[cfg(test)]
const LIMITS: (u64, u64, u64) = (950, 650, 25);
#[derive(Default)]
struct Handoff {
    auto_return: bool,
    card: Option<fs::File>,
    guard: Ledger,
}

fn supervise(
    watcher: &mut Watcher,
    editor_path: &Path,
    resuming: bool,
    handoff: &mut Handoff,
) -> i32 {
    let state = power();
    // Give invalid / unsupported watcher invocations a chance to exit.
    thread::sleep(ms(80));
    let watched = watcher.alive() && !boundary();
    if resuming && (!watched || state.as_deref() != Some("active") || !may_resume()) {
        yield_screen();
        return 0;
    }
    if watcher.event()
        || state.as_deref().is_some_and(|s| s != "active")
        || (pin() && (state.is_none() || !watched))
    {
        eprintln!("Power: locked, transitioning or PIN state uncertain, launch refused");
        yield_screen();
        return 1;
    }
    let scribe = has("scribe");
    let version = firmware();
    let supported = firmware_supported(&version);
    let fallback = off();
    let active = state.as_deref() == Some("active");
    // UI ownership can fail or be rolled back without disabling wake.
    // A disabled card or an unavailable Blanket service must also leave
    // the wake listener operational. PIN and recovery policy still win.
    let mut hybrid = watched && active && scribe && supported && !fallback;
    let reason = if !watched {
        Some("power watcher unavailable")
    } else if !active {
        Some("power state unknown")
    } else {
        wake::disabled_reason(scribe, supported)
    };
    handoff.auto_return = reason.is_none();
    if let Some(reason) = reason {
        eprintln!("Power: automatic return unavailable ({reason})");
    }
    eprintln!(
        "Supervisor armed: watcher={watched} active={active} scribe={scribe} firmware={version} supported={supported} fallback={fallback} hybrid={hybrid} auto_return={}",
        handoff.auto_return
    );
    if state.is_some() && !mark("can-probe") {
        return 1;
    }
    let mut cmd = Command::new(editor_path);
    cmd.arg("--device");
    let input = if handoff.auto_return {
        wake::card_input(&mut cmd, &mut handoff.card)
    } else {
        Stdio::null()
    };
    // The user can toggle the card while editing, so provision the anonymous
    // descriptor independently of that setting and check it again on sleep.
    eprintln!(
        "Sleep: card_enabled={} buffer_ready={} (screen checked again at sleep)",
        crate::resume::card_enabled(),
        handoff.card.is_some()
    );
    let Ok(mut editor) = spawn_with_input(cmd, input) else {
        eprintln!("Editor: spawn failed");
        return 1;
    };
    let mut ledger = Ledger::default();
    let mut prepared = false;
    let mut checked_wm = false;
    let mut beat = String::new();
    let mut last = Instant::now();
    let mut probe = last;
    let mut fallback_check = last;
    let mut yielded = None;
    let mut permit = false;
    let mut failed = false;
    let mut last_pulse = Instant::now();
    let mut rc = loop {
        if last_pulse.elapsed() >= ms(if cfg!(test) { 150 } else { 2000 }) {
            pulse();
            last_pulse = Instant::now();
        }
        let status = match editor.try_wait() {
            Ok(value) => value,
            Err(_) => {
                terminate(&mut editor);
                break 1;
            }
        };
        let now = Instant::now();
        let lost = watched && !watcher.alive();
        let mut transition = watcher.event() || lost || stopping();
        // If the event utility is unavailable, use only the older
        // framebuffer path and poll readable power state as a backup.
        if !watched && state.is_some() && probe.elapsed() >= ms(1500) && yielded.is_none() {
            probe = now;
            transition |= !watcher.active();
        }
        if transition && yielded.is_none() {
            eprintln!("Power: transition, releasing editor input");
            yield_screen();
            yielded = Some(now);
            hybrid = false;
            // For an eligible handoff, keep only the renderers we already
            // own paused. Never stop anything new at a power boundary.
            if lost
                || !handoff.auto_return
                || !may_resume()
                || has("request")
                || handoff.card.is_none()
                || !crate::resume::card_enabled()
            {
                failed |= !ledger.restore();
            }
        }
        if let Some(s) = status {
            break s.code().unwrap_or(1);
        }
        if let Some(at) = yielded {
            if ledger.changed() && (at.elapsed() >= ms(1100) || pin() || lost || stopping()) {
                failed |= !ledger.restore();
            }
            // A hung app must not hold the keypad. A cooperating app can
            // finish its save after closing its input descriptors.
            if (at.elapsed() >= ms(800) && !has("released")) || at.elapsed() >= ms(5000) {
                eprintln!("Watchdog: forcing input release after power transition");
                terminate(&mut editor);
                break 1;
            }
            thread::sleep(ms(30));
            continue;
        }
        let current = read("alive");
        if !current.is_empty() && current != beat {
            if resuming && beat.is_empty() {
                wake::report("Resumed editor reached its first frame");
            }
            beat = current;
            last = now;
        }
        if last.elapsed() >= ms(if beat.is_empty() { LIMITS.0 } else { LIMITS.1 }) {
            eprintln!(
                "Watchdog: {} timeout",
                if beat.is_empty() {
                    "startup"
                } else {
                    "heartbeat"
                }
            );
            terminate(&mut editor);
            break 1;
        }
        if has("verify") {
            // A large foreign frame could be a lock screen. Authorize the
            // repair only after a fresh active response. No work on strokes.
            if !watcher.active() || (watched && !watcher.alive()) {
                yield_screen();
                continue;
            }
            clear("verify");
            mark("approved");
        }
        if has("request") && !permit {
            // The editor keeps exclusive input until the clean handoff.
            if !watcher.active() || (watched && !watcher.alive()) {
                yield_screen();
                continue;
            }
            permit = mark("permit");
        }
        if hybrid && !beat.is_empty() && !permit {
            let mut rollback = false;
            let mut sleep_display = false;
            // Keep the user partition out of the regular heartbeat loop.
            if !prepared || fallback_check.elapsed() >= ms(if cfg!(test) { 120 } else { 3000 }) {
                rollback = off();
                fallback_check = now;
            }
            if !prepared && !rollback {
                if !watcher.active() {
                    yield_screen();
                    continue;
                }
                if !watcher.alive() {
                    yield_screen();
                    continue;
                }
                // Kindle's window manager can submit a wallpaper frame
                // before the sleep event. Arm while power is confirmed active,
                // under the same durable ownership checks as the status bars.
                sleep_display = handoff.auto_return
                    && handoff.card.is_some()
                    && crate::resume::card_enabled()
                    && may_resume()
                    && match wake::standard_screen() {
                        Ok(()) => true,
                        Err(why) => {
                            eprintln!("Sleep: initial screen check skipped ({why}), will recheck on sleep");
                            false
                        }
                    };
                prepared = true;
                rollback = !ledger.prepare();
                if !watcher.alive() {
                    yield_screen();
                    continue;
                }
            }
            // Keep the original interference-only path in native sleep mode.
            if !rollback && !checked_wm && (sleep_display || has("damage")) && !pin() {
                checked_wm = true;
                if !watcher.active() {
                    yield_screen();
                    continue;
                }
                if !watcher.alive() {
                    yield_screen();
                    continue;
                }
                if let Some(r) = awesome() {
                    rollback = !ledger.suspend(r);
                    if sleep_display && !rollback {
                        eprintln!("UI: guarded sleep display armed")
                    }
                } else {
                    eprintln!("UI: no unique running Awesome renderer");
                }
            }
            if ledger.changed() && probe.elapsed() >= ms(5000) {
                probe = now;
                rollback |= ledger.renderers.iter().any(|r| r.state() != Some('T'));
            }
            if rollback {
                eprintln!("UI: partial failure, ownership change or fallback file, rolling back");
                hybrid = false;
                if !ledger.restore() {
                    failed = true;
                    yield_screen();
                    continue;
                }
            } else if ledger.changed() && !has("quiet") && !boundary() {
                mark("quiet");
                eprintln!("UI: confirmed suppression, adaptive guard available");
            }
        }
        thread::sleep(ms(LIMITS.2));
    };
    eprintln!("Editor exit {rc}");
    // No restored UI can be held hostage by a failed e-ink driver.
    if watcher.event() || stopping() || (watched && !watcher.alive()) {
        yield_screen();
    }
    if has("pen-on") {
        reset_pen();
    }
    if has("panel")
        && !has("pen-on")
        && watcher.active()
        && !stopping()
        && (!watched || watcher.alive())
    {
        eprintln!("Recovery: awake panel handoff");
        let from = format!("if={}", lock().join("panel").display());
        let to = format!("of={}", system("/dev/fb0").display());
        if command("dd", &[&from, &to, "bs=65536", "conv=notrunc"], 1200).is_some()
            && !watcher.event()
        {
            command("eips", &["-f"], 700);
        }
    }
    if rc == 0
        && !failed
        && !has("pen-on")
        && has("sleep")
        && has("released")
        && !has("request")
        && handoff.auto_return
        && may_resume()
        && watcher.alive()
        && crate::resume::card_enabled()
        && wake::complete(handoff.card.as_ref())
        && yielded.is_some_and(|at| at.elapsed() < ms(1100))
    {
        handoff.guard = std::mem::take(&mut ledger);
        eprintln!(
            "Power: sleep handoff, renderers guarded={}",
            handoff.guard.changed()
        );
    }
    if (ledger.changed() && !ledger.restore()) || failed || has("pen-on") {
        rc = 1;
    } else if permit && has("released") && !boundary() {
        // The scriptlet can capture a blank frame while Library is closing.
        // Refreshing that frame again cannot reconstruct the Home UI. Let
        // Kindle paint it after the renderer ledger and input are released.
        // Recheck power *after* restoration, which can involve several retries.
        if watcher.active() && (!watched || watcher.alive()) && !boundary() && (watched || !pin()) {
            let requested = command(
                "lipc-set-prop",
                &[
                    "com.lab126.appmgrd",
                    "start",
                    "app://com.lab126.booklet.home",
                ],
                900,
            );
            if rc == 0 && !watcher.event() && !boundary() {
                mark("finished");
            }
            if requested.is_some() {
                eprintln!("Recovery: requested native Home redraw");
            } else {
                eprintln!("Recovery: Home redraw unavailable, keeping panel handoff");
            }
        } else {
            eprintln!("Recovery: skipping Home redraw at power boundary");
        }
    }
    // Never submit a late frame after a slow save or service recovery.
    if yielded.is_some_and(|at| at.elapsed() > ms(2500)) {
        handoff.card = None;
        eprintln!("Sleep: keeping native screen (slow handoff)");
    }
    rc
}
// The same verified executable owns device probing, editor, wake and pen
// cleanup for the whole session. Emergency recovery runs from the USB copy.
fn runtime() -> PathBuf {
    #[cfg(test)]
    return std::env::var_os("FOLIO_FIXTURE_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|| APP.into());
    #[cfg(not(test))]
    std::env::current_exe().unwrap_or_else(|_| APP.into())
}

fn snapshot(wake: bool) -> Option<()> {
    pulse();
    command(runtime().to_str()?, &["--check-device"], 3000)?;
    if stopping() || (wake && (!may_resume() || boundary())) {
        return None;
    }
    pulse();
    let from = format!("if={}", system("/dev/fb0").display());
    let to = format!("of={}", lock().join("panel").display());
    command("dd", &[&from, &to, "bs=65536", "count=352"], 2500)?;
    (fs::metadata(lock().join("panel")).ok()?.len() > 0).then_some(())
}

pub fn run() -> i32 {
    eprintln!("folio-kindle-runtime/1 Folio {}", env!("CARGO_PKG_VERSION"));
    if !setup()
        || has("owned")
        || snapshot(false).is_none()
        || fs::write("unclean-v2", b"running\n").is_err()
        || !mark("armed")
    {
        return 1;
    }
    let editor = runtime();
    let mut watcher = Watcher::start();
    let mut resuming = false;
    let code = loop {
        pulse();
        let mut handoff = Handoff::default();
        let code = supervise(&mut watcher, &editor, resuming, &mut handoff);
        let clean = code == 0
            && !read("alive").is_empty()
            && (!has("owned") || handoff.guard.changed())
            && !has("pen-on");
        if !has("sleep") {
            break code;
        }
        if !clean || !handoff.auto_return || !has("released") || has("request") {
            // Never clear an unrecovered ledger left by the editor supervisor.
            if handoff.guard.changed() && !handoff.guard.restore() {
                break 1;
            }
            let reason = wake::current_reason().unwrap_or(if !handoff.auto_return {
                "listener or startup state unavailable"
            } else if has("request") {
                "close requested"
            } else {
                "incomplete editor handoff"
            });
            wake::report(&format!(
                "Manual return · {reason} (exit={code}, clean={clean}, released={})",
                has("released")
            ));
            break code;
        }
        let next = match rearm(&mut watcher, handoff) {
            Ok(next) => next,
            Err(reason) => {
                wake::report(&format!("Manual return · {reason}"));
                break code;
            }
        };
        wake::report("Wake accepted · starting editor");
        watcher = next;
        resuming = true;
    };
    if !has("owned") && !has("pen-on") {
        clear("armed");
    }
    code
}
