//! Synchronisation with other devices, with the same targets and the same data as on the phone. What
//! happens there is the work of the shared core; here is only when it happens, and with which account.

use super::{App, Paths, now};
use crate::backend::WindowId;
use crate::config;
use crate::http::Network;
use crate::settings::Settings;
use browser_core::sharing::Share;
use browser_core::storage::{Account, Kind};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

/// After a failure, the server is left alone for a while.
const RETRY: u64 = 30 * 60;

#[derive(Default)]
pub struct State {
    path: PathBuf,
    /// What the key belongs to: kind, address and user as in the settings.
    account: String,
    /// The address that it has led to.
    place: String,
    key: String,
    pub success: u64,
    tried: u64,
    pub error: Option<String>,
    pub is_running: bool,
    is_waiting: bool,
    /// The account that is used now, named like `account`.
    current: String,
    /// Typed by the user for an account, until the browser ends.
    password: Option<(String, String)>,
    /// Whether programs are running that say which account it is.
    is_preparing: bool,
}

/// Kind, address and user, unless a program is to say so.
fn name_of(s: &Settings) -> Option<String> {
    let is_known = s.awaits("sync.url").is_none() && s.awaits("sync.user").is_none();
    is_known.then(|| format!("{} {} {}", s.get("sync.kind"), s.get("sync.url"), s.get("sync.user")))
}

impl State {
    pub fn load(paths: &Paths) -> Self {
        let path = paths.data.join("sync");
        let v: Value = fs::read(&path).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
        let text = |name: &str| v[name].as_str().unwrap_or("").to_string();
        Self { path, account: text("account"), place: text("place"), key: text("key"), success: v["success"].as_u64().unwrap_or(0), ..Self::default() }
    }

    fn save(&self) -> Result<(), String> {
        if self.key.is_empty() {
            return match fs::remove_file(&self.path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        let v = json!({"account": self.account, "place": self.place, "key": self.key, "success": self.success});
        config::write(&self.path, v.to_string().as_bytes()).map_err(|e| format!("{}: {e}", self.path.display()))
    }
}

impl App {
    pub fn is_sync_on(&self) -> bool {
        !self.set("sync.url").is_empty() || self.config.settings.awaits("sync.url").is_some()
    }

    pub fn is_sync_connected(&self) -> bool {
        self.is_sync_on() && !self.sync.key.is_empty() && name_of(&self.config.settings).is_none_or(|n| n == self.sync.account)
    }

    /// The account with its password, which may have to be asked for.
    pub fn with_account(&mut self, window: WindowId, may_ask: bool, then: impl FnOnce(&mut App, Account) + 'static) {
        if std::mem::replace(&mut self.sync.is_preparing, true) && !may_ask {
            return;
        }
        self.with_late(&["sync.url", "sync.user"], move |app, settings| {
            app.sync.is_preparing = false;
            match settings {
                Ok(s) => app.with_password(&s, window, may_ask, then),
                Err(e) => app.sync_failed(e),
            }
        });
    }

    fn with_password(&mut self, s: &Settings, window: WindowId, may_ask: bool, then: impl FnOnce(&mut App, Account) + 'static) {
        let kind = match s.get("sync.kind") {
            "caldav" => Kind::CalDav,
            "carddav" => Kind::CardDav,
            "folder" => Kind::Folder,
            _ => Kind::WebDav,
        };
        let name = name_of(s).unwrap_or_default();
        self.sync.current.clone_from(&name);
        let mut url = s.get("sync.url").to_string();
        if kind == Kind::Folder {
            url = config::resolve(&url, None).display().to_string();
        }
        let account = Account { kind, url, user: s.get("sync.user").into(), ..Account::default() };
        if kind == Kind::Folder || account.user.is_empty() {
            return then(self, account);
        }
        if let Some((_, password)) = self.sync.password.clone().filter(|(n, _)| *n == name) {
            return then(self, Account { password, ..account });
        }
        if std::mem::replace(&mut self.sync.is_preparing, true) && !may_ask {
            return;
        }
        self.with_late(&["sync.password"], move |app, settings| {
            app.sync.is_preparing = false;
            match settings.map(|s| s.get("sync.password").to_string()) {
                Ok(password) if !password.is_empty() => then(app, Account { password, ..account }),
                Ok(_) if may_ask => app.ask_password(window, name, account, then),
                Ok(_) => {}
                Err(e) => app.sync_failed(e),
            }
        });
    }

    fn ask_password(&mut self, window: WindowId, name: String, account: Account, then: impl FnOnce(&mut App, Account) + 'static) {
        let text = format!("password of {} for {}", account.user, account.url);
        self.ask(Err(window), "", &text, super::line::Form::Line { secret: true, files: false }, "", move |app, answer| {
            if let Some(password) = answer.filter(|a| !a.is_empty()) {
                app.sync.password = Some((name, password.clone()));
                then(app, Account { password, ..account });
            }
        });
    }

    fn sync_failed(&mut self, error: String) {
        self.sync.is_running = false;
        self.sync.tried = now();
        // It may be wrong, so it is asked for again.
        self.sync.password = None;
        if self.sync.error.as_ref() != Some(&error) {
            self.error(format!("synchronisation: {error}"));
        }
        self.sync.error = Some(error);
    }

    pub fn sync_connect(&mut self, window: WindowId) -> Result<(), String> {
        if !self.is_sync_on() {
            return Err("first say where to, for example: set --save sync.url https://…, and the same for sync.kind and sync.user. browser:sync explains them".into());
        }
        let secret = || super::line::Form::Line { secret: true, files: false };
        self.ask(Err(window), "", "password that encrypts the data, the same on all devices", secret(), "", move |app, password| {
            let Some(password) = password.filter(|p| !p.is_empty()) else { return };
            app.with_account(window, true, move |app, account| {
                app.sync.is_running = true;
                let guard = app.guard.clone();
                let name = app.sync.current.clone();
                app.work(move || {
                    let result = guard.engine.sync_connect(&Network, &account, &password);
                    Box::new(move |app| match result {
                        Err(e) => app.sync_failed(e.to_string()),
                        Ok(c) => {
                            app.sync.is_running = false;
                            app.sync.error = None;
                            (app.sync.account, app.sync.place, app.sync.key) = (name, c.url.clone(), c.key.clone());
                            app.sync.success = 0;
                            if let Err(e) = app.sync.save() {
                                return app.error(e);
                            }
                            app.name_device();
                            app.message(if c.created { "New storage for synchronised data was made there. Other devices need the same account and password." } else { "Connected to the other devices." });
                            app.exchange(account, false);
                        }
                    })
                });
            });
        });
        Ok(())
    }

    /// What others see in their list of devices.
    fn name_device(&self) {
        let engine = &self.guard.engine;
        let is_named = engine.store().records().get("device", engine.device()).is_some();
        if !is_named {
            let name = fs::read_to_string("/etc/hostname").unwrap_or_default();
            let name = if name.trim().is_empty() { "computer" } else { name.trim() };
            let change = browser_core::store::Change::new("device", engine.device(), json!({"name": name, "client": "desktop"}));
            let _ = engine.apply(&[change]);
        }
    }

    pub fn sync_disconnect(&mut self) {
        self.sync = State { path: std::mem::take(&mut self.sync.path), ..State::default() };
        match self.sync.save() {
            Ok(()) => self.message("The key is forgotten. What is on the server stays there."),
            Err(e) => self.error(e),
        }
    }

    pub fn sync_now(&mut self, by_user: bool) -> Result<(), String> {
        if !self.is_sync_connected() {
            return if by_user { Err("not connected. The command is sync-connect".into()) } else { Ok(()) };
        }
        if self.sync.is_running {
            return if by_user { Err("this is already happening".into()) } else { Ok(()) };
        }
        let window = self.active;
        self.with_account(window, by_user, move |app, account| {
            if app.sync.current != app.sync.account {
                return app.sync_failed("this is another account than the one that is connected. The command is sync-connect".into());
            }
            let account = Account { url: app.sync.place.clone(), ..account };
            if by_user {
                app.sync.error = None;
            }
            app.exchange(account, by_user);
        });
        Ok(())
    }

    /// Says so at the end, if the user is waiting for it.
    fn exchange(&mut self, account: Account, by_user: bool) {
        self.sync.is_running = true;
        let (guard, key) = (self.guard.clone(), self.sync.key.clone());
        self.work(move || {
            let result = guard.engine.sync(&Network, &account, &key);
            Box::new(move |app| match result {
                Err(e) => app.sync_failed(e.to_string()),
                Ok(report) => {
                    app.sync.is_running = false;
                    app.sync.success = now();
                    app.sync.tried = now();
                    app.sync.error = (!report.errors.is_empty()).then(|| report.errors.join("\n"));
                    if let Some(e) = app.sync.error.clone() {
                        app.error(format!("synchronisation: {e}"));
                    } else if by_user {
                        app.message("synchronised");
                    }
                    if let Err(e) = app.sync.save() {
                        app.error(e);
                    }
                    if !report.changed.is_empty() {
                        app.changed_by_others(&report.changed);
                    }
                }
            })
        });
    }

    /// After a change. Several in a row are sent together.
    pub fn sync_soon(&mut self) {
        if !self.config.settings.is("sync.on-change") || !self.is_sync_connected() || std::mem::replace(&mut self.sync.is_waiting, true) {
            return;
        }
        self.after(Duration::from_secs(60), |app| {
            app.sync.is_waiting = false;
            if app.guard.engine.sync_pending() && app.may_try() {
                let _ = app.sync_now(false);
            }
        });
    }

    fn may_try(&self) -> bool {
        self.sync.error.is_none() || now().saturating_sub(self.sync.tried) > RETRY
    }

    pub fn sync_if_due(&mut self) {
        let hours = self.config.settings.number("sync.hours");
        let is_due = hours > 0.0 && now().saturating_sub(self.sync.success) as f64 > hours * 3600.0;
        let is_pending = self.config.settings.is("sync.on-change") && self.guard.engine.sync_pending();
        if (is_due || is_pending) && self.may_try() {
            let _ = self.sync_now(false);
        }
    }

    pub fn sync_share(&mut self, group: &str, with: &str) -> Result<(), String> {
        let share = match with {
            "all" => Share::All,
            "kind" => Share::Kind,
            "none" | "off" => Share::Off,
            other => return Err(format!("\"{other}\" is not all, kind or none")),
        };
        let changed = self.guard.engine.share(group, share)?;
        self.changed_by_others(&changed);
        self.sync_soon();
        self.message(format!("{group}: {with}"));
        Ok(())
    }
}
