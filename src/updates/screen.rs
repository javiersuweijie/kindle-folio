use super::*;
use std::process::Stdio;
pub struct Screen {
    prefs: Prefs,
    next: Instant,
    state: State,
    release: Option<Release>,
    child: Option<Child>,
    busy: &'static str,
    confirm: bool,
    configured: bool,
    message: String,
}
impl Default for Screen {
    fn default() -> Self {
        let mut screen = Self {
            prefs: Prefs::default(),
            next: Instant::now() + Duration::from_secs(12),
            state: State::default(),
            release: None,
            child: None,
            busy: "",
            confirm: false,
            configured: false,
            message: String::new(),
        };
        screen.reload();
        screen
    }
}
impl Screen {
    fn reload(&mut self) {
        self.confirm = false;
        if safe_mode() {
            return;
        }
        self.configured = trust().is_ok();
        self.prefs = Prefs::load().unwrap_or_default();
        self.state = State::load().unwrap_or_default();
        self.release = latest(&self.prefs)
            .ok()
            .map(|p| p.1)
            .filter(|r| r.build > build(VERSION).unwrap_or(0) && r.build >= self.state.highest);
    }
    pub fn badge(&self) -> bool {
        self.state.pending.is_some()
            || self
                .release
                .as_ref()
                .is_some_and(|r| self.prefs.skipped != r.version)
    }
    fn start(&mut self, action: &str) -> R<()> {
        if safe_mode() {
            return Err("Updates paused in safe mode".into());
        }
        if !self.configured && action != "health" {
            return Err("Copy your public updates/trust.json file first".into());
        }
        let mut cmd = Command::new(std::env::current_exe()?);
        cmd.args(["--update", action])
            .env_remove("FOLIO_PANEL")
            .stdin(Stdio::null());
        if action == "download" {
            cmd.arg(
                &self
                    .release
                    .as_ref()
                    .ok_or("Check for updates first")?
                    .sha256,
            );
        }
        self.child = Some(cmd.spawn()?);
        self.busy = if action == "health" {
            "Checking services…"
        } else if action == "check" {
            "Checking for updates…"
        } else {
            "Downloading and verifying…"
        };
        self.message.clear();
        self.confirm = false;
        Ok(())
    }
    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    fn change(&mut self, cmd: &str) -> R<()> {
        let _lock = lock()?;
        let mut p = Prefs::load()?;
        let mut s = State::load()?;
        if s.trial.is_some() {
            return Err("Close Folio once to confirm the new editor".into());
        }
        self.message.clear();
        match cmd {
            "cancel" => {
                s.pending = None;
                s.notice = "Update cancelled".into();
                s.store()?;
                self.message = s.notice;
            }
            "rollback" if s.pending.is_none() => {
                if !self.confirm {
                    self.confirm = true;
                    return Ok(());
                }
                let prev = s.previous.clone().ok_or("No previous editor")?;
                // Verification runs in the bootstrap before launching the selected slot.
                s.pending = Some(prev);
                s.notice = if runtime_updates() {
                    "Previous runtime selected for the next launch"
                } else {
                    "Previous editor selected for the next launch"
                }
                .into();
                s.store()?;
            }
            "automatic" => {
                p.manual = !p.manual;
                p.store()?
            }
            "channel" if s.pending.is_none() => {
                p.beta = !p.beta;
                p.last = 0;
                p.checked = 0;
                p.skipped.clear();
                p.notice.clear();
                p.store()?;
                self.message = "Channel changed · check for updates".into();
            }
            "skip" if s.pending.is_none() => {
                let v = self
                    .release
                    .as_ref()
                    .ok_or("Check for updates first")?
                    .version
                    .clone();
                p.skipped = if p.skipped == v { String::new() } else { v };
                p.notice.clear();
                p.store()?;
            }
            _ => return Err("Finish the pending update first".into()),
        }
        self.reload();
        Ok(())
    }
}
fn connected() -> bool {
    #[cfg(target_os = "linux")]
    return fs::read_to_string("/proc/net/route").is_ok_and(|routes| {
        routes.lines().any(|line| {
            let mut fields = line.split_whitespace();
            let iface = fields.next().unwrap_or("");
            (!cfg!(feature = "kindle") || iface.starts_with("wlan") || iface.starts_with("mlan"))
                && fields.next() == Some("00000000")
        })
    });
    #[cfg(windows)]
    return panel::connected();
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        // Inspect existing interfaces. Never turn a network interface on.
        let mut first = std::ptr::null_mut();
        unsafe {
            if libc::getifaddrs(&mut first) != 0 {
                return false;
            }
            let mut cur = first;
            let mut found = false;
            while !cur.is_null() {
                let item = &*cur;
                if !item.ifa_addr.is_null()
                    && item.ifa_flags & libc::IFF_UP as u32 != 0
                    && item.ifa_flags & libc::IFF_LOOPBACK as u32 == 0
                    && matches!(
                        (*item.ifa_addr).sa_family as i32,
                        libc::AF_INET | libc::AF_INET6
                    )
                {
                    found = true;
                    break;
                }
                cur = item.ifa_next;
            }
            libc::freeifaddrs(first);
            found
        }
    }
}
impl App {
    pub fn tick_updates(&mut self) {
        let u = &mut self.updates;
        if let Some(job) = u.child.as_mut() {
            match job.try_wait() {
                Ok(None) => return,
                Ok(Some(status)) => {
                    u.reload();
                    u.message = if !status.success() && !u.prefs.notice.starts_with("Update failed")
                    {
                        "Update interrupted · try again".into()
                    } else {
                        u.prefs.notice.clone()
                    };
                }
                Err(_) => u.message = "Update process stopped".into(),
            }
            u.child = None;
            u.busy = "";
            if matches!(
                self.menu.as_str(),
                "updates" | "services" | "library" | "serviceHealth"
            ) {
                self.dirty = true
            }
            return;
        }
        if u.configured
            && !u.prefs.manual
            && u.state.pending.is_none()
            && u.state.trial.is_none()
            && Instant::now() >= u.next
            && self.menu.is_empty()
            && self.changed.is_none()
            && !(self.sync && self.due <= Instant::now())
        {
            u.next = Instant::now() + Duration::from_secs(300);
            if (u.prefs.last > stamp() || stamp().saturating_sub(u.prefs.last) >= 86_400_000)
                && connected()
            {
                let _ = u.start("check");
            }
        }
    }
    pub fn update_action(&mut self, cmd: &str) -> R<()> {
        if cmd == "health" && self.menu == "updates" {
            self.show("serviceHealth");
            return Ok(());
        }
        if cmd == "probe"
            && self.menu == "serviceHealth"
            && self.updates.child.is_none()
            && self.job.is_none()
        {
            return self.updates.start("health");
        }
        if cmd == "open" {
            self.updates.reload();
            self.show("updates");
            return Ok(());
        }
        if self.menu != "updates" {
            return Ok(());
        }
        if safe_mode() {
            return Err("Remove folio/safe-mode and reopen Folio".into());
        }
        if self.updates.child.is_some() {
            return Err("Update in progress".into());
        }
        if cmd == "quit"
            && (self.updates.state.pending.is_some() || self.updates.state.trial.is_some())
        {
            // Use the regular quit path, including ink flush and trial confirmation.
            return self.action("quit");
        }
        if matches!(cmd, "download" | "check") {
            if self.job.is_some() {
                return Err("Wait for the current job to finish".into());
            }
            return self.updates.start(cmd);
        }
        self.updates.change(cmd)
    }
    pub fn render_updates(&mut self) {
        let u = &self.updates;
        let g = &mut self.board;
        g.fill(a(0., 0., 744., 992.), BG);
        g.hit(a(0., 0., 744., 992.), "noop");
        g.button("arrow-left", 38., 37., 24., BLACK, "close");
        g.text("Sync & services", 75., 43., 18., BOLD, BLACK);
        g.fill(a(0., 73., 744., 1.), 144);
        g.text("Software updates", 52., 142., 32., BOLD, BLACK);
        g.text(
            &format!(
                "Folio {VERSION}   ·   {}",
                if safe_mode() {
                    "Kindle Scribe · Safe mode"
                } else if runtime_updates() {
                    "Kindle Scribe · Runtime updates"
                } else if cfg!(feature = "kindle") {
                    "Editor only · update the launcher via USB"
                } else if cfg!(windows) {
                    "Windows x64"
                } else {
                    "Desktop"
                }
            ),
            54.,
            182.,
            18.,
            FONT,
            60,
        );
        let busy = u.child.is_some() || safe_mode();
        let pending = u.state.pending.as_ref();
        let trial = u.state.trial.is_some();
        let mut lines = vec![];
        let mut primary = Some(("Check for updates", "check"));
        let mut secondary = None;
        let title = if safe_mode() {
            primary = None;
            lines.push("Running the recovery copy from your USB install.".into());
            lines.push("Remove folio/safe-mode and reopen Folio to resume updates.".into());
            "Updates paused".into()
        } else if trial {
            primary = Some(("Close Folio", "quit"));
            lines.push(
                if runtime_updates() {
                    "Close Folio normally to keep this version."
                } else {
                    "Close Folio to keep this editor."
                }
                .into(),
            );
            lines.push("An interrupted first session restores the previous version.".into());
            if runtime_updates() {
                "Trying the new Kindle runtime"
            } else {
                "Trying the new editor"
            }
            .to_owned()
        } else if let Some(slot) = pending {
            primary = Some(("Close Folio", "quit"));
            secondary = Some(("Cancel update", "cancel"));
            lines.push(
                if runtime_updates() {
                    "Close and reopen to try the new launcher and editor."
                } else {
                    "Close Folio, then open it again to try this editor."
                }
                .into(),
            );
            lines.push(
                if runtime_updates() {
                    "The USB recovery copy stays available."
                } else {
                    "Your current editor is still available for recovery."
                }
                .into(),
            );
            format!(
                "Ready to try Folio {}",
                u.state.name(slot).unwrap_or_default()
            )
        } else if !u.configured {
            primary = None;
            lines.push("Copy the public trust.json from your release setup to".into());
            lines.push("the updates folder inside your Folio data folder.".into());
            lines.push("Reopen this screen to connect.".into());
            "Set up signed updates".into()
        } else if let Some(r) = &u.release {
            lines.clone_from(&r.changes);
            if u.prefs.skipped == r.version {
                secondary = Some(("Undo skip", "skip"))
            } else {
                primary = Some(("Download & install", "download"));
                secondary = Some(("Skip version", "skip"))
            }
            format!(
                "Folio {}    ·    {:.1} MB",
                r.version,
                r.size as f64 / 1_000_000.
            )
        } else {
            lines.push("Folio checks GitHub Releases when idle and online.".into());
            lines.push("You decide when to download and install.".into());
            if u.prefs.checked > 0 && u.prefs.last == u.prefs.checked {
                "Up to date"
            } else {
                "Check for a new release"
            }
            .into()
        };
        g.round(a(52., 219., 640., 331.), 16., 95, 1.);
        g.text(&title, 79., 270., 23., BOLD, BLACK);
        for (i, line) in lines.iter().take(5).enumerate() {
            g.text(
                &g.fit(line, 575., 18., FONT),
                79.,
                312. + i as f32 * 29.,
                18.,
                FONT,
                47,
            );
        }
        if busy {
            g.center(u.busy, 372., 499., 19., BOLD, BLACK);
        } else {
            if let Some((label, cmd)) = primary {
                let r = a(78., 461., 337., 61.);
                g.round(r, 11., BLACK, 0.);
                g.center(label, 246., 499., 19., BOLD, 255);
                g.hit(r, format!("update:{cmd}"));
            }
            if let Some((label, cmd)) = secondary {
                g.center(label, 545., 499., 18., BOLD, BLACK);
                g.hit(a(430., 461., 230., 61.), format!("update:{cmd}"));
            }
        }
        let checked = if u.prefs.checked == 0 {
            "Never".to_string()
        } else {
            match stamp().saturating_sub(u.prefs.checked) / 60_000 {
                0 => "Just now".into(),
                1..=59 => format!(
                    "{} min ago",
                    stamp().saturating_sub(u.prefs.checked) / 60_000
                ),
                m => format!("{} h ago", m / 60),
            }
        };
        let prev = u
            .state
            .previous
            .as_ref()
            .and_then(|slot| u.state.name(slot));
        for (i, (label, value, cmd, on)) in [
            (
                "Automatic checks",
                if safe_mode() {
                    "Paused"
                } else if u.prefs.manual {
                    "Off"
                } else {
                    "Daily"
                },
                "automatic",
                !trial,
            ),
            (
                "Release channel",
                if u.prefs.beta { "Beta" } else { "Stable" },
                "channel",
                !trial && pending.is_none(),
            ),
            (
                "Last successful check",
                checked.as_str(),
                "check",
                u.configured && !trial && pending.is_none(),
            ),
            (
                if u.confirm {
                    "Tap again to restore"
                } else if runtime_updates() {
                    "Restore previous runtime"
                } else {
                    "Restore previous editor"
                },
                prev.as_deref().unwrap_or("Unavailable"),
                "rollback",
                prev.is_some() && !trial && pending.is_none(),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 612. + i as f32 * 72.;
            let col = if on && !busy { BLACK } else { 106 };
            g.text(label, 55., y, 18., BOLD, col);
            let right = if on { 652. } else { 687. };
            g.text(value, right - g.width(value, 18., FONT), y, 18., FONT, col);
            if on && !busy {
                g.icon(
                    if cmd == "check" {
                        "refresh-cw"
                    } else {
                        "chevron-right"
                    },
                    679.,
                    y - 6.,
                    19.,
                    BLACK,
                );
                g.hit(a(46., y - 41., 650., 68.), format!("update:{cmd}"));
            }
            g.fill(a(54., y + 28., 636., 1.), 170);
        }
        let notice = if !u.message.is_empty() {
            &u.message
        } else if !u.state.notice.is_empty() {
            &u.state.notice
        } else {
            &u.prefs.notice
        };
        for (i, line) in g.wrap(notice, 630., 16., FONT).iter().take(2).enumerate() {
            g.text(line, 54., 892. + i as f32 * 22., 16., FONT, 45);
        }
        if safe_mode() {
            return;
        }
        g.text("Service health", 54., 960., 17., BOLD, BLACK);
        g.icon("chevron-right", 679., 954., 19., BLACK);
        g.hit(a(46., 930., 650., 60.), "update:health");
    }
}

impl App {
    pub fn render_health(&mut self) {
        let data = read::<Value>(&path("health.json")).unwrap_or_default();
        let g = &mut self.board;
        g.fill(a(0., 0., 744., 992.), BG);
        g.hit(a(0., 0., 744., 992.), "noop");
        g.button("arrow-left", 38., 37., 24., BLACK, "close");
        g.text("Software updates", 75., 43., 18., BOLD, BLACK);
        g.fill(a(0., 73., 744., 1.), 144);
        g.text("Service health", 52., 142., 32., BOLD, BLACK);
        let checked = data["checked"]
            .as_u64()
            .map(|n| format!("Last check · {} min ago", stamp().saturating_sub(n) / 60000))
            .unwrap_or_else(|| "No checks yet".into());
        g.text(&checked, 54., 182., 18., FONT, 60);
        for (i, (title, key, label)) in [
            ("Folio editor", "", "Running on this device"),
            (
                "Sync Worker",
                "sync",
                "WebDAV, PDF, Trash and reset capabilities",
            ),
            (
                "MCP Worker",
                "mcp",
                "Public discovery only · no access to your notes",
            ),
            (
                "GitHub Releases",
                "updates",
                "Signed manifest for the selected channel",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 260. + 115. * i as f32;
            let value = if key.is_empty() {
                VERSION
            } else {
                data[key].as_str().unwrap_or("Not checked")
            };
            g.text(title, 54., y, 20., BOLD, BLACK);
            g.text(value, 686. - g.width(value, 17., FONT), y, 17., FONT, BLACK);
            g.text(label, 54., y + 35., 17., FONT, 70);
            g.fill(a(54., y + 68., 636., 1.), 155);
        }
        let r = a(54., 752., 636., 62.);
        g.round(r, 12., BLACK, 0.);
        let busy = self.updates.child.is_some() || self.job.is_some();
        g.center(
            if busy {
                "Please wait…"
            } else {
                "Check services"
            },
            372.,
            791.,
            19.,
            BOLD,
            255,
        );
        if !busy {
            g.hit(r, "update:probe")
        }
        g.text(
            "Checks do not upload notebooks or change your vault.",
            54.,
            867.,
            17.,
            FONT,
            70,
        );
    }
}
