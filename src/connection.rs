// Only the WebDAV subsection belongs to this form. A read-only probe must succeed
// for the exact URL, username and password before "Save & sync" is available.
use super::*;
use std::io::Write;
use std::process::Stdio;
#[derive(Default)]
pub struct Connection {
    url: String,
    username: String,
    password: String,
    saved: bool,
    verified: bool,
    pub editing: bool,
    forget: bool,
    notice: String,
}
impl Connection {
    fn values(&self) -> Value {
        json!({"url":self.url,"username":self.username,"password":self.password,"enabled":true})
    }
    fn normalized(input: &str) -> R<String> {
        let addr = input.trim();
        let host_only = !addr.contains("://");
        let addr = if host_only {
            format!("https://{addr}")
        } else {
            addr.to_owned()
        };
        let mut url = endpoint(&Value::String(addr))?;
        if url.host_str().is_none() {
            return Err("Enter your Worker hostname".into());
        }
        if url.path() == "/"
            && (host_only || url.host_str().is_some_and(|s| s.ends_with(".workers.dev")))
        {
            url.set_path("/dav/")
        }
        if !url.path().ends_with('/') {
            url.path_segments_mut().map_err(|_| "Invalid URL")?.push("");
        }
        Ok(url.to_string())
    }
    fn validate(&self) -> R<()> {
        if self.url.is_empty() {
            return Err("Enter the Worker URL first".into());
        }
        endpoint(&json!(self.url))?;
        if self.username.is_empty()
            || self.username.contains(':')
            || self.username.chars().any(char::is_control)
        {
            return Err("Check the WebDAV username".into());
        }
        if self.password.is_empty() || self.password.chars().any(char::is_control) {
            return Err("Enter the WebDAV app password".into());
        }
        Ok(())
    }
}
fn config() -> PathBuf {
    root().join("folio.json")
}
fn update(value: Option<Value>) -> R<()> {
    let mut cfg = jsonfile(&config())?;
    if let Some(v) = value {
        cfg["webdav"] = v;
    } else if let Some(map) = cfg.as_object_mut() {
        map.remove("webdav");
    }
    put(&config(), &serde_json::to_vec_pretty(&cfg)?)
}
impl App {
    pub fn open_connection(&mut self) -> R<()> {
        if self.probing {
            return Err("Connection test in progress".into());
        }
        let settings = jsonfile(&config())?;
        let cfg = &settings["webdav"];
        self.sync = cfg["enabled"] == true;
        self.connection = Connection {
            url: cfg["url"].as_str().unwrap_or("").into(),
            username: cfg["username"].as_str().unwrap_or("folio").into(),
            password: cfg["password"].as_str().unwrap_or("").into(),
            saved: cfg.is_object(),
            ..Default::default()
        };
        self.show("connection");
        Ok(())
    }
    pub fn commit_field(&mut self) -> R<()> {
        let val = &self.entry.text;
        if val.len() > 1024 || val.chars().any(char::is_control) {
            return Err("Enter a single line up to 1024 bytes".into());
        }
        let c = &mut self.connection;
        match self.entry.mode.as_str() {
            "dav-url" => {
                let new_url = Connection::normalized(val)?;
                if new_url != c.url {
                    c.password.clear();
                    c.url = new_url;
                }
            }
            "dav-user" => {
                let user = val.trim();
                if user.is_empty() || user.contains(':') {
                    return Err("Enter a username without a colon".into());
                }
                c.username = user.into();
            }
            "dav-pass" => c.password = val.to_owned(),
            _ => return Err("Unknown field".into()),
        }
        self.entry = Entry::default();
        c.verified = false;
        c.editing = true;
        c.notice.clear();
        c.forget = false;
        self.show("connection");
        Ok(())
    }
    pub fn connection_action(&mut self, action: &str) -> R<()> {
        if action == "close" {
            self.entry = Entry::default();
            if self.menu == "edit" {
                self.show("connection");
            } else {
                self.connection = Connection::default();
                self.show("services");
            }
            return Ok(());
        }
        if self.probing {
            return Err("Testing the connection…".into());
        }
        if action != "forget" {
            self.connection.forget = false
        }
        match action {
            "url" => self.edit("dav-url", "Worker URL", &self.connection.url.clone()),
            "user" => self.edit(
                "dav-user",
                "WebDAV username",
                &self.connection.username.clone(),
            ),
            "pass" => self.edit("dav-pass", "WebDAV app password", ""),
            "probe" => {
                if self.job.is_some() {
                    return Err("A background task is still running".into());
                }
                self.connection.validate()?;
                self.connection.verified = false;
                let data = serde_json::to_vec(&self.connection.values())?;
                let mut job = Command::new(std::env::current_exe()?)
                    .args(["--worker", "probe"])
                    .env_remove("FOLIO_PANEL")
                    .stdin(Stdio::piped())
                    .spawn()?;
                // Keep the password off command lines, logs and temporary files.
                let send = job
                    .stdin
                    .take()
                    .ok_or("No connection pipe")?
                    .write_all(&data);
                if let Err(e) = send {
                    let _ = job.wait();
                    return Err(e.into());
                }
                self.job = Some(job);
                self.probing = true;
                self.silent = false;
                self.connection.notice = "Checking the folder without uploading notes…".into();
            }
            "enable" => {
                if self.job.is_some() {
                    return Err("Please wait for the current job".into());
                }
                if !self.connection.verified {
                    return Err("Test the connection before saving".into());
                }
                trash::load()?.check_scope(&self.connection.values())?;
                update(Some(self.connection.values()))?;
                self.open_sync_retry = None;
                self.sync = true;
                self.connection.saved = true;
                self.connection.editing = false;
                self.connection.notice = "Syncing your notes…".into();
                self.due = Instant::now();
                self.run("sync", "")?;
                self.msg.clear();
            }
            "pause" | "forget" => {
                if self.job.is_some() {
                    return Err("Wait for the current transfer to finish".into());
                }
                if action == "pause" {
                    let mut saved = jsonfile(&config())?["webdav"].clone();
                    if saved.is_object() {
                        saved["enabled"] = json!(false);
                        update(Some(saved))?;
                    }
                    self.open_sync_retry = None;
                    self.sync = false;
                    self.connection.notice = "Sync paused. Your settings are saved.".into();
                } else if !self.connection.forget {
                    self.connection.forget = true;
                    self.connection.notice =
                        "Tap again to forget this login. Notes stay on both sides.".into();
                } else {
                    update(None)?;
                    self.open_sync_retry = None;
                    self.open_connection()?;
                    self.connection.notice = "Login removed from this device.".into();
                    self.status.clear();
                }
            }
            _ => {}
        }
        Ok(())
    }
    pub fn connection_result(&mut self, success: bool) {
        if self.probing {
            self.probing = false;
            if self.menu == "connection" {
                self.connection.verified = success;
                self.connection.notice = self.status.clone();
                self.dirty = true;
            }
        } else if self.menu == "connection" && !self.silent {
            self.connection.notice = self.status.clone();
            self.dirty = true;
        }
    }
    pub fn render_connection(&mut self) {
        let g = &mut self.board;
        let c = &self.connection;
        g.fill(a(0., 0., 744., 992.), BG);
        g.button("arrow-left", 38., 37., 24., BLACK, "close");
        g.text("Sync & services", 75., 43., 18., BOLD, BLACK);
        let state = if self.sync {
            "Open, wake & every 5 min"
        } else {
            "Sync off"
        };
        g.text(state, 706. - g.width(state, 16., FONT), 43., 16., FONT, 55);
        g.fill(a(0., 73., 744., 1.), 144);
        g.text("WebDAV sync", 54., 144., 32., BOLD, BLACK);
        g.text(
            "Connect a Cloudflare Worker or a WebDAV folder.",
            55.,
            184.,
            19.,
            FONT,
            65,
        );
        for (i, (label, value, hint, cmd)) in [
            (
                "Worker URL",
                c.url.as_str(),
                "folio-sync.your-name.workers.dev",
                "url",
            ),
            ("Username", c.username.as_str(), "folio", "user"),
            (
                "App password",
                if c.password.is_empty() {
                    ""
                } else {
                    "••••••••••••"
                },
                "Enter your WebDAV password",
                "pass",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 241. + i as f32 * 115.;
            g.text(label, 55., y, 16., BOLD, 45);
            let r = a(54., y + 14., 636., 61.);
            g.round(r, 11., 86, 1.);
            g.hit(r, format!("dav:{cmd}"));
            let t = if value.is_empty() { hint } else { value };
            let title = g.fit(t, 545., 18., FONT);
            g.text(
                &title,
                73.,
                y + 51.,
                18.,
                FONT,
                if value.is_empty() { 112 } else { BLACK },
            );
            g.icon("pencil", 656., y + 45., 19., 55);
        }
        g.text(
            "Testing only reads the folder. Saving starts two-way sync",
            55.,
            594.,
            17.,
            FONT,
            63,
        );
        g.text(
            "of your notes and stores this password on the device.",
            55.,
            620.,
            17.,
            FONT,
            63,
        );
        let ready = c.verified && self.job.is_none();
        for (x, label, cmd, filled) in [
            (
                54.,
                if self.probing {
                    "Testing…"
                } else {
                    "Test connection"
                },
                "probe",
                !ready,
            ),
            (379., "Save & sync", "enable", ready),
        ] {
            let r = a(x, 661., 311., 60.);
            g.round(r, 12., if filled { BLACK } else { BG }, 0.);
            g.round(r, 12., if filled { BLACK } else { 136 }, 1.);
            g.center(
                label,
                x + 155.5,
                698.,
                18.,
                BOLD,
                if filled {
                    255
                } else if cmd == "enable" {
                    124
                } else {
                    BLACK
                },
            );
            g.hit(r, format!("dav:{cmd}"));
        }
        let notice = if c.notice.is_empty() {
            "Use your Worker password. Keep Cloudflare keys off the device."
        } else {
            &c.notice
        };
        for (i, s) in g
            .wrap(notice, 628., 16., FONT)
            .into_iter()
            .take(3)
            .enumerate()
        {
            g.text(&s, 55., 763. + i as f32 * 23., 16., FONT, 40);
        }
        if c.saved {
            g.fill(a(54., 846., 636., 1.), 175);
            if self.sync {
                g.text("Pause sync", 55., 900., 17., BOLD, BLACK);
                g.hit(a(46., 859., 220., 65.), "dav:pause");
            }
            let label = if c.forget {
                "Confirm forget"
            } else {
                "Forget login"
            };
            g.text(
                label,
                687. - g.width(label, 17., BOLD),
                900.,
                17.,
                BOLD,
                BLACK,
            );
            g.hit(a(485., 859., 214., 65.), "dav:forget");
        }
    }
}
