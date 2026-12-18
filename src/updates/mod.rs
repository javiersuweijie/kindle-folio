// Legacy launchers authorize only the editor. The Kindle USB bootstrap adds
// a separate signed runtime role, with independent state and rollback slots.
use super::*;
use serde::{Deserialize, Serialize};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
mod github;
mod screen;
pub use screen::Screen;

const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ENGINE: &str = concat!("folio-engine/", env!("CARGO_PKG_VERSION"), "/schema1");
const LIMIT: u64 = 48 * 1024 * 1024;
const PLATFORM: &str = if cfg!(feature = "kindle") {
    "kindle"
} else if cfg!(windows) {
    "windows-x64"
} else {
    "macos"
};
const SLOT_EXE: &str = if cfg!(windows) { "folio.exe" } else { "folio" };
pub fn runtime_updates() -> bool {
    cfg!(feature = "kindle")
        && std::env::var_os("FOLIO_BOOTSTRAP_PROTOCOL").as_deref()
            == Some(std::ffi::OsStr::new("2"))
}
pub fn safe_mode() -> bool {
    runtime_updates() && std::env::var_os("FOLIO_SAFE_MODE").is_some()
}
fn target() -> &'static str {
    if runtime_updates() {
        "kindle-runtime"
    } else {
        PLATFORM
    }
}
fn dir() -> PathBuf {
    let updates = root().join("updates");
    if runtime_updates() {
        updates.join("runtime-v1")
    } else {
        updates
    }
}
fn path(file: &str) -> PathBuf {
    dir().join(file)
}
fn slot_path(name: &str) -> PathBuf {
    debug_assert!(matches!(name, "a" | "b"));
    path(if name == "a" { "slot-a" } else { "slot-b" })
}
fn log(msg: &str) {
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path("update.log"))
    {
        let _ = writeln!(f, "{} {msg}", stamp());
    }
}
fn read<T: serde::de::DeserializeOwned>(file: &Path) -> R<T> {
    if !fs::symlink_metadata(file)?.is_file() || fs::metadata(file)?.len() > 16384 {
        return Err("Invalid update metadata".into());
    }
    Ok(serde_json::from_slice(&fs::read(file)?)?)
}
fn save(file: &Path, data: &impl Serialize) -> R<()> {
    put(file, &serde_json::to_vec(data)?)?;
    #[cfg(unix)]
    fs::File::open(file.parent().ok_or("Missing update folder")?)?.sync_all()?;
    Ok(())
}
fn lock() -> R<fs::File> {
    let base = root().join("updates");
    fs::create_dir_all(&base)?;
    if !fs::symlink_metadata(&base)?.is_dir() {
        return Err("Invalid updates folder".into());
    }
    fs::create_dir_all(dir())?;
    if !fs::symlink_metadata(dir())?.is_dir() {
        return Err("Invalid updates directory".into());
    }
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path(".lock"))?;
    f.try_lock()
        .map_err(|_| "An update is already in progress")?;
    Ok(f)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Trust {
    origin: String,
    public_key: String,
    mcp_origin: Option<String>,
}
fn trust() -> R<Trust> {
    // A user pin takes precedence, even when malformed. The original bootstrap
    // still needs the Worker origin in this file to verify and roll back slots.
    let file = root().join("updates/trust.json");
    let t: Trust = if file.try_exists()? {
        read(&file).map_err(|_| "Check updates/trust.json")?
    } else {
        Trust {
            origin: "https://github.com".into(),
            public_key: option_env!("FOLIO_UPDATE_PUBLIC_KEY")
                .filter(|s| !s.is_empty())
                .ok_or("Add updates/trust.json to set up updates")?
                .into(),
            mcp_origin: None,
        }
    };
    let url = url::Url::parse(&t.origin)?;
    let local = cfg!(any(
        all(windows, test),
        all(target_os = "linux", any(test, not(feature = "kindle")))
    )) && url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1");
    if !(local || url.scheme() == "https")
        || url.origin().ascii_serialization() != t.origin
        || STANDARD.decode(&t.public_key)?.len() != 32
    {
        return Err("Check the update origin and public key".into());
    }
    Ok(t)
}
#[derive(Serialize, Deserialize, Clone)]
struct Envelope {
    payload: String,
    signature: String,
}
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Release {
    version: String,
    build: u64,
    platform: String,
    channel: String,
    size: u64,
    sha256: String,
    minimum_launcher: u32,
    runtime_protocol: Option<u32>,
    minimum_sync_protocol: u32,
    data_schema: u32,
    rollback_compatible: bool,
    changes: Vec<String>,
}
fn build(v: &str) -> Option<u64> {
    fn n(s: &str) -> Option<u64> {
        let i = s.parse::<u64>().ok()?;
        (i < 1000 && i.to_string() == s).then_some(i)
    }
    let (version, beta) = if let Some((v, b)) = v.split_once("-beta.") {
        (v, n(b)?)
    } else {
        (v, 1000)
    };
    let mut nums = version.split('.');
    let a = n(nums.next()?)?;
    let b = n(nums.next()?)?;
    let c = n(nums.next()?)?;
    (nums.next().is_none() && beta > 0).then_some(((a * 1000 + b) * 1000 + c) * 1000 + beta)
}
impl Envelope {
    fn verify(&self, trust: &Trust) -> R<Release> {
        ring::signature::UnparsedPublicKey::new(
            &ring::signature::ED25519,
            STANDARD.decode(&trust.public_key)?,
        )
        .verify(self.payload.as_bytes(), &STANDARD.decode(&self.signature)?)
        .map_err(|_| "Release signature rejected")?;
        let r: Release = serde_json::from_str(&self.payload)?;
        if r.platform != target()
            || build(&r.version) != Some(r.build)
            || r.channel
                != if r.version.contains('-') {
                    "beta"
                } else {
                    "stable"
                }
            || !(8193..=LIMIT).contains(&r.size)
            || r.sha256.len() != 64
            || !r.sha256.bytes().all(|c| c.is_ascii_hexdigit())
            || r.changes.len() > 5
            || r.changes
                .iter()
                .any(|s| s.len() > 120 || s.chars().any(char::is_control))
        {
            return Err("Invalid release or wrong device".into());
        }
        let compatible = if runtime_updates() {
            r.minimum_launcher == 2 && r.runtime_protocol == Some(1)
        } else {
            r.minimum_launcher <= 1 && r.runtime_protocol.is_none()
        };
        if !compatible
            || r.minimum_sync_protocol > 1
            || r.data_schema != 1
            || !r.rollback_compatible
        {
            return Err("Incompatible release · back up and update manually".into());
        }
        Ok(r)
    }
}
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct State {
    // Empty slot = the immutable engine embedded in the launcher.
    active: String,
    previous: Option<String>,
    pending: Option<String>,
    trial: Option<String>,
    base: String,
    highest: u64,
    notice: String,
}
impl State {
    fn load() -> R<Self> {
        let s: Self = if path("active.json").try_exists()? {
            read(&path("active.json"))?
        } else {
            Self::default()
        };
        if std::iter::once(&s.active)
            .chain(s.previous.iter())
            .chain(s.pending.iter())
            .chain(s.trial.iter())
            .any(|x| !matches!(x.as_str(), "" | "a" | "b"))
        {
            return Err("Invalid slot state".into());
        }
        Ok(s)
    }
    fn store(&self) -> R<()> {
        save(&path("active.json"), self)
    }
    fn bundled_version(&self) -> &str {
        if self.base.is_empty() {
            VERSION
        } else {
            &self.base
        }
    }
    fn name(&self, slot: &str) -> Option<String> {
        if slot.is_empty() {
            Some(self.bundled_version().to_owned())
        } else {
            Some(manifest(slot).ok()?.version)
        }
    }
}
#[derive(Deserialize, Serialize, Default)]
#[serde(default)]
struct Prefs {
    manual: bool,
    beta: bool,
    last: u64,
    skipped: String,
    checked: u64,
    notice: String,
}
impl Prefs {
    fn load() -> R<Self> {
        if path("settings.json").try_exists()? {
            read(&path("settings.json"))
        } else if runtime_updates() && root().join("updates/settings.json").try_exists()? {
            // Inherit preferences once, never a cached check or editor state.
            let old: Self = read(&root().join("updates/settings.json"))?;
            Ok(Self {
                manual: old.manual,
                beta: old.beta,
                ..Default::default()
            })
        } else {
            Ok(Self::default())
        }
    }
    fn store(&self) -> R<()> {
        save(&path("settings.json"), self)
    }
    fn channel(&self) -> &'static str {
        if self.beta {
            "beta"
        } else {
            "stable"
        }
    }
}
fn manifest(slot: &str) -> R<Release> {
    read::<Envelope>(&slot_path(slot).join("release.json"))?.verify(&trust()?)
}
// Verify the signed file is an AMD64 PE32+ application before launch.
fn windows_x64(file: &Path) -> R<bool> {
    use std::io::{Seek, SeekFrom};
    let mut f = fs::File::open(file)?;
    let mut dos = [0u8; 64];
    f.read_exact(&mut dos)?;
    if &dos[..2] != b"MZ" {
        return Ok(false);
    }
    let offset = u32::from_le_bytes(dos[60..64].try_into()?) as u64;
    f.seek(SeekFrom::Start(offset))?;
    let mut pe = [0u8; 26];
    f.read_exact(&mut pe)?;
    Ok(offset >= 64
        && &pe[..6] == b"PE\0\0\x64\x86"
        && pe[22] & 2 != 0
        && pe[23] & 0x20 == 0
        && pe[24..26] == [11, 2])
}
fn verify_binary(file: &Path, r: &Release) -> R<()> {
    let meta = fs::symlink_metadata(file)?;
    if !meta.is_file() || meta.len() != r.size || pdfsync::digest(file)? != r.sha256 {
        return Err("Update file incomplete or damaged".into());
    }
    let mut h = [0; 20];
    fs::File::open(file)?.read_exact(&mut h)?;
    // The Linux simulation runs a signed native stub. All distributed
    // Kindle builds require a 32-bit little-endian ARM ELF.
    let good = if cfg!(all(feature = "kindle", not(test))) {
        &h[..6] == b"\x7fELF\x01\x01" && h[18..] == [40, 0]
    } else if cfg!(windows) {
        windows_x64(file)?
    } else if cfg!(target_os = "macos") {
        h[..8] == [207, 250, 237, 254, 12, 0, 0, 1]
    } else {
        &h[..4] == b"\x7fELF"
    };
    if !good {
        return Err("Wrong update architecture".into());
    }
    Ok(())
}
fn verified(slot: &str) -> R<Option<PathBuf>> {
    if slot.is_empty() {
        return Ok(None);
    }
    let folder = slot_path(slot);
    if !fs::symlink_metadata(&folder)?.is_dir() {
        return Err("Invalid slot".into());
    }
    let file = folder.join(SLOT_EXE);
    verify_binary(&file, &manifest(slot)?)?;
    Ok(Some(file))
}

fn battery(level: Option<u8>) -> R<()> {
    match level {
        Some(30..=100) => Ok(()),
        Some(0..=29) => Err("Charge to at least 30% before updating".into()),
        _ => Err("Cannot check battery · update postponed".into()),
    }
}
fn power() -> R<()> {
    if !cfg!(feature = "kindle") {
        return Ok(());
    }
    let mut level = None;
    for p in [
        "/sys/class/power_supply/battery/capacity",
        "/sys/class/power_supply/bq27541-0/capacity",
        "/sys/class/power_supply/bq27xxx-battery.0/capacity",
        "/sys/class/power_supply/BAT0/capacity",
    ] {
        level = fs::read_to_string(p)
            .ok()
            .and_then(|t| t.trim().parse().ok());
        if level.is_some() {
            break;
        }
    }
    if level.is_none() {
        use std::process::Stdio;
        if let Ok(mut cmd) = Command::new("lipc-get-prop")
            .args(["com.lab126.powerd", "battLevel"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            let started = Instant::now();
            loop {
                if let Ok(Some(status)) = cmd.try_wait() {
                    if status.success() {
                        let mut value = String::new();
                        if let Some(out) = cmd.stdout.take() {
                            let _ = out.take(16).read_to_string(&mut value);
                        }
                        level = value.trim().parse().ok();
                    }
                    break;
                }
                if started.elapsed() > Duration::from_millis(900) {
                    let _ = cmd.kill();
                    let _ = cmd.wait();
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
    battery(level)
}

// Only the original bootstrap selects a candidate. A trial has to render,
// stay responsive, and finish a clean session before it replaces active.
fn choose() -> R<Option<PathBuf>> {
    if !dir().is_dir() && !(runtime_updates() && root().join("force-rollback").try_exists()?) {
        return Ok(None);
    }
    let _lock = lock()?;
    let mut s = State::load()?;
    if !s.base.is_empty() && s.base != VERSION {
        // A newer full USB launcher or Mac bundle always wins over local slots.
        s = State {
            base: VERSION.into(),
            notice: if runtime_updates() {
                "New USB version installed"
            } else {
                "New bundled editor installed"
            }
            .into(),
            ..Default::default()
        };
        s.store()?;
    }
    let force = root().join("force-rollback");
    if force.try_exists()? {
        if s.trial.is_none() && s.pending.is_none() {
            s.active = s.previous.take().unwrap_or_default();
        }
        s.pending = None;
        s.trial = None;
        s.notice = if runtime_updates() {
            "USB recovery · using previous version"
        } else {
            "USB recovery · using previous editor"
        }
        .into();
        s.store()?;
        let _ = fs::remove_file(force);
    } else if s.trial.take().is_some() {
        s.notice = if runtime_updates() {
            "Interrupted trial · restored previous version"
        } else {
            "Interrupted trial · restored previous editor"
        }
        .into();
        s.store()?;
    } else if let Some(pending) = s.pending.clone() {
        if s.previous.as_ref() != Some(&pending) && power().is_err() {
            s.notice = "Charge to 30% or check battery · install postponed".into();
            s.store()?;
        } else if let Ok(file) = verified(&pending) {
            s.trial = s.pending.take();
            s.store()?;
            log("Trial started");
            return Ok(file);
        } else {
            s.pending = None;
            s.notice = if runtime_updates() {
                "Update damaged · kept current version"
            } else {
                "Update damaged · kept current editor"
            }
            .into();
            s.store()?;
        }
    }
    if let Ok(file) = verified(&s.active) {
        return Ok(file);
    }
    s.active = s
        .previous
        .take()
        .filter(|p| verified(p).is_ok())
        .unwrap_or_default();
    s.notice = if runtime_updates() {
        "Verification failed · restored safe copy"
    } else {
        "Editor verification failed · restored safe copy"
    }
    .into();
    s.store()?;
    verified(&s.active)
}
pub fn select() -> Option<PathBuf> {
    choose().unwrap_or_else(|e| {
        log(&format!("Bundled fallback: {e}"));
        None
    })
}
#[cfg(not(feature = "kindle"))]
pub fn complete(ok: bool, ran: &Path) {
    finish_session(ok, ran, false)
}

pub fn finish_session(ok: bool, ran: &Path, runtime_fault: bool) {
    if !dir().is_dir() {
        return;
    }
    let result = (|| -> R<()> {
        let _lock = lock()?;
        let mut s = State::load()?;
        if let Some(slot) = s.trial.take() {
            let selected = if slot.is_empty() {
                !["a", "b"]
                    .iter()
                    .any(|id| ran == slot_path(id).join(SLOT_EXE))
            } else {
                ran == slot_path(&slot).join(SLOT_EXE)
            };
            if ok && selected {
                s.previous = Some(std::mem::replace(&mut s.active, slot));
                s.notice = if runtime_updates() {
                    "Kindle runtime confirmed after a clean session"
                } else {
                    "Editor confirmed after a clean session"
                }
                .into();
            } else {
                s.notice = if runtime_updates() {
                    "Trial not confirmed · restored previous version"
                } else {
                    "Trial failed · restored previous editor"
                }
                .into();
            }
            s.store()?;
            log(&s.notice);
        } else if runtime_fault
            && runtime_updates()
            && !s.active.is_empty()
            && ran == slot_path(&s.active).join(SLOT_EXE)
        {
            // Even a previously confirmed runtime can fail before startup
            // or lose its supervisor. Verify the fallback on the next boot.
            s.active = s.previous.take().unwrap_or_default();
            s.pending = None;
            s.notice = "Supervisor failed · returning to previous version".into();
            s.store()?;
            log(&s.notice);
        }
        Ok(())
    })();
    if let Err(e) = result {
        log(&format!("Confirmation deferred: {e}"))
    }
}

fn latest(p: &Prefs) -> R<(Envelope, Release)> {
    let env: Envelope = read(&path("latest.json"))?;
    let r = env.verify(&trust()?)?;
    if r.channel != p.channel() {
        return Err("Check the selected channel first".into());
    }
    Ok((env, r))
}
fn check(p: &mut Prefs) -> R<String> {
    let t = trust()?;
    let (env, tag) = github::latest(&t, p.beta)?;
    let r = env.verify(&t)?;
    if r.channel != p.channel() || tag.is_some_and(|v| v != r.version) {
        return Err("Release channel or tag mismatch".into());
    }
    let state = State::load()?;
    if r.build < state.highest && r.build > build(VERSION).unwrap_or(0) {
        return Err("Stale update rejected".into());
    }
    save(&path("latest.json"), &env)?;
    p.checked = stamp();
    p.last = p.checked;
    Ok(if r.build <= build(VERSION).unwrap_or(0) {
        if runtime_updates() {
            "Folio is up to date"
        } else {
            "Your editor is up to date"
        }
        .into()
    } else if r.version == p.skipped {
        "You skipped this release".into()
    } else {
        format!("Version {} available", r.version)
    })
}
fn stage(p: &Prefs, expected: &str) -> R<String> {
    let mut s = State::load()?;
    let (env, r) = latest(p)?;
    if r.sha256 != expected
        || r.build <= build(VERSION).unwrap_or(0)
        || r.build < s.highest
        || s.pending.is_some()
        || s.trial.is_some()
        || r.version == p.skipped
    {
        return Err("Release changed · check again".into());
    }
    power()?;
    reserve_storage(r.size)?;
    let next = if s.active == "a" { "b" } else { "a" };
    let dest = slot_path(next);
    fs::create_dir_all(&dest)?;
    if !fs::symlink_metadata(&dest)?.is_dir() {
        return Err("Invalid slot folder".into());
    }
    let tmp = dest.join("download.partial");
    if tmp.try_exists()? {
        fs::remove_file(&tmp)?
    }
    let result = (|| -> R<()> {
        let res = github::download(&trust()?, &r.version)?;
        if res
            .header("Content-Length")
            .and_then(|n| n.parse().ok())
            .is_some_and(|n: u64| n != r.size)
        {
            return Err("Wrong download size".into());
        }
        let mut options = fs::OpenOptions::new();
        #[cfg(unix)]
        options.mode(0o755);
        let mut file = options.write(true).create_new(true).open(&tmp)?;
        let mut source = res.into_reader().take(r.size + 1);
        if std::io::copy(&mut source, &mut file)? != r.size {
            return Err("Download interrupted".into());
        }
        file.sync_all()?;
        drop(file);
        verify_binary(&tmp, &r)?;
        power()?;
        // Retire the previous fallback only once the entire candidate has verified.
        if s.previous.as_deref() == Some(next) {
            s.previous = None;
            s.store()?
        }
        fs::rename(&tmp, dest.join(SLOT_EXE))?;
        save(&dest.join("release.json"), &env)?;
        verified(next)?;
        s.highest = s.highest.max(r.build);
        if s.base.is_empty() {
            s.base = VERSION.into()
        }
        s.pending = Some(next.into());
        s.notice = "Verified · close Folio and reopen to try it".into();
        s.store()
    })();
    let _ = fs::remove_file(tmp);
    result?;
    Ok(s.notice)
}
pub fn job(args: &[String]) -> R<()> {
    if safe_mode() {
        return Err("Updates paused in safe mode".into());
    }
    let _lock = lock()?;
    let mut p = Prefs::load()?;
    let result = match args.first().map(String::as_str) {
        Some("health") => return services(),
        Some("check") => {
            p.last = stamp();
            p.store()?;
            check(&mut p)
        }
        Some("download") => stage(&p, args.get(1).ok_or("Select a release first")?),
        _ => return Err("Unknown update job".into()),
    };
    p.notice = match &result {
        Ok(s) => s.clone(),
        Err(e) => format!("Update failed · {e}"),
    };
    log(&p.notice);
    p.store()?;
    result.map(|_| ())
}
#[cfg(all(unix, not(feature = "kindle")))]
pub fn desktop() -> R<()> {
    use std::os::unix::process::CommandExt;
    if let Some(file) = select() {
        let error = Command::new(file).arg("--slot").exec();
        complete(false, Path::new(""));
        log(&format!("Could not open editor: {error}"));
    }
    Ok(())
}

fn services() -> R<()> {
    let cfg = jsonfile(&root().join("folio.json")).unwrap_or_default();
    let sync = if cfg["webdav"]["enabled"] == true {
        dav::capabilities(&cfg["webdav"]).unwrap_or("Check connection")
    } else {
        "Sync off"
    };
    let mut mcp = "Optional · not configured";
    let mut updates = "Setup required";
    if let Ok(t) = trust() {
        let mut p = Prefs::load()?;
        updates = if check(&mut p).is_ok() {
            p.last = p.checked;
            p.notice.clear();
            p.store()?;
            "Signature verified"
        } else {
            "No verified release"
        };
        if let Some(origin) = t.mcp_origin {
            mcp = if discovery(&origin).is_ok() {
                "OAuth discovered"
            } else {
                "Check address"
            };
        }
    }
    save(
        &path("health.json"),
        &json!({"sync":sync,"mcp":mcp,"updates":updates,"checked":stamp()}),
    )
}
fn discovery(origin: &str) -> R<()> {
    let url = url::Url::parse(origin)?;
    if url.scheme() != "https" || url.origin().ascii_serialization() != origin {
        return Err("Check MCP origin".into());
    }
    let response = client()
        .get(&format!(
            "{origin}/.well-known/oauth-protected-resource/mcp"
        ))
        .timeout(Duration::from_secs(10))
        .call()
        .map_err(network)?;
    let data: Value = serde_json::from_reader(response.into_reader().take(16384))?;
    if data["resource"] != format!("{origin}/mcp") {
        return Err("MCP discovery failed".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_order() {
        assert!(build("0.10.0") > build("0.10.0-beta.999"));
        assert!(build("1.0.0-beta.1") > build("0.999.999"));
        for v in [
            "v1.2.3",
            "9.8",
            "0.9.0-beta.0",
            "01.1.1",
            "0.1.1/../bad",
            "1.0.0-rc.1",
        ] {
            assert!(build(v).is_none())
        }
    }
    #[test]
    fn scribe_charge_and_save_reserve() {
        assert!(battery(None).is_err());
        assert!(battery(Some(29)).is_err());
        assert!(battery(Some(101)).is_err());
        assert!(battery(Some(30)).is_ok());
        assert!(check_storage(83 * 1024 * 1024, 20 * 1024 * 1024).is_err());
        assert!(check_storage(84 * 1024 * 1024, 20 * 1024 * 1024).is_ok());
    }
}

#[cfg(all(windows, test))]
mod windows_test;
