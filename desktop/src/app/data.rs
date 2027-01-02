//! What is kept: data of sites, downloads, files that can be edited, filter lists, the session.

use super::{App, Download, Paths, now};
use crate::backend::{DownloadState, Profile, ViewId, WindowId};
use crate::config;
use crate::dark::Dark;
use crate::guard;
use crate::http::Network;
use browser_core::bookmark_text::{Outline, keep_comments};
use browser_core::engine::{Engine, affects_filters};
use browser_core::files;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How filter lists are updated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Update {
    /// Also those that are not old enough.
    pub force: bool,
    /// Somebody is waiting for it, and wants to know the result.
    pub by_user: bool,
}

impl App {
    // ---- Data of sites ----

    /// Deletes what sites have stored that are not open any more, unless it may stay.
    pub fn forget_closed_sites(&mut self) {
        let open: BTreeSet<&String> = self.tabs.values().filter(|t| !t.private).flat_map(|t| &t.sites).collect();
        let closed: BTreeSet<String> = self.guard.stored_sites(false).into_iter().filter(|s| !open.contains(s)).collect();
        if !closed.is_empty() {
            self.clear_sites(closed, false);
        }
    }

    /// At the beginning, cookies can be there that may not stay: after a crash, or if the rules were
    /// changed in the meantime.
    pub fn load_old_cookies(&mut self) {
        if self.paths.data.join("sites/Cookies").exists() {
            let id = self.number();
            self.old_cookies = Some(id);
            self.backend.load_cookies(Profile::Normal, id);
        }
    }

    fn old_cookies_loaded(&mut self, done: bool) {
        self.old_cookies = None;
        if !done {
            self.error("Cookies from earlier sessions could not be checked. This is tried again at the next start.");
        }
        for cookie in self.backend.cookies(Profile::Normal) {
            let site = cookie.site();
            let is_open = self.tabs.values().any(|t| !t.private && t.sites.contains(&site));
            if !is_open && !self.guard.keeps_cookies(&cookie.domain) {
                self.backend.delete_cookie(Profile::Normal, &cookie);
            }
        }
        self.begin();
    }

    /// `all`: also what may stay.
    fn clear_sites(&mut self, sites: BTreeSet<String>, all: bool) {
        let origins = self.guard.origins_to_clear(&sites, all);
        let domains: BTreeSet<String> = sites.iter().cloned().chain(self.guard.origins(&sites).iter().map(|o| guard::site(o))).collect();
        for cookie in self.backend.cookies(Profile::Normal) {
            if domains.contains(&cookie.site()) && (all || !self.guard.keeps_cookies(&cookie.domain)) {
                self.backend.delete_cookie(Profile::Normal, &cookie);
            }
        }
        if origins.is_empty() {
            return self.guard.forget(&sites, all);
        }
        let id = self.number();
        self.clearing.insert(id, (sites, all));
        self.backend.clear(Profile::Normal, &origins, id);
    }

    pub fn cleared(&mut self, id: u64, done: bool) {
        if self.old_cookies == Some(id) {
            return self.old_cookies_loaded(done);
        }
        let Some((mut sites, all)) = self.clearing.remove(&id) else { return };
        if done {
            // A site that was opened again in the meantime can have stored something new.
            sites.retain(|s| !self.tabs.values().any(|t| !t.private && t.sites.contains(s)));
            self.guard.forget(&sites, all);
        } else if !self.quitting {
            self.error("The data of a site could not be deleted. This is tried again later.");
        }
        if self.clearing.is_empty() {
            if self.quitting {
                return self.ended();
            }
            self.begin();
        }
    }

    pub fn clear_data(&mut self, what: &str, site: Option<String>) -> Result<(), String> {
        match what {
            "cache" => {
                self.backend.clear_cache(Profile::Normal);
                self.backend.clear_cache(Profile::Private);
            }
            "history" => {
                for profile in [Profile::Normal, Profile::Private] {
                    self.backend.clear_visited(profile);
                }
                self.visited.clear();
                self.closed.clear();
                self.lines.clear();
                self.guard.forget_requests();
                let _ = fs::remove_file(self.paths.data.join("history"));
            }
            "site" => {
                let site = site.filter(|s| !s.is_empty()).ok_or("this page does not belong to a site")?;
                self.clear_sites(BTreeSet::from([site]), true);
            }
            "all" => {
                let mut sites: BTreeSet<String> = self.guard.stored_sites(true).into_iter().collect();
                // Cookies that may stay are not in that list.
                for c in self.backend.cookies(Profile::Normal) {
                    sites.insert(c.site());
                    self.backend.delete_cookie(Profile::Normal, &c);
                }
                self.clear_sites(sites, true);
            }
            other => return Err(format!("unknown data \"{other}\"")),
        }
        self.message("deleted");
        Ok(())
    }

    // ---- Downloads ----

    pub fn new_download(&mut self, id: u64, view: ViewId, size: Option<u64>, url: &str, name: &str) {
        let name = crate::language::file_name(name);
        let directory = config::resolve(self.set("download.directory"), None);
        let path = unused(&directory.join(&name));
        let window = self.tabs.get(&view).map_or(self.active, |t| t.window);
        self.downloads.push(Download { id, name, path: path.clone(), size, received: 0, state: DownloadState::Waiting });
        if !self.config.settings.is("download.ask") {
            return self.start_download(id, &path);
        }
        // Of `blob:` and `data:`, only the page says where they are from.
        let page = self.tabs.get(&view).and_then(|t| guard::origin(&t.url)).or_else(|| self.tabs.get(&view).and_then(|t| guard::origin(&self.tabs.get(&t.opener?)?.url)));
        let from = guard::origin(url.strip_prefix("blob:").unwrap_or(url)).or(page).unwrap_or_else(|| "a page without an address of its own".into());
        // A tab that was only opened for it is closed, so the question is for the window.
        self.close_empty_tab(view);
        let size = size.map_or(String::new(), |s| format!(" ({})", bytes(s)));
        self.ask_path(window, &from, &format!("save{size} as"), &path, move |app, path| match path {
            Some(path) => app.start_download(id, &path),
            None => app.cancel_download(id),
        });
    }

    /// Asks where to write a file, and whether to replace one. `proposal` contains a safe name.
    pub fn ask_path(&mut self, window: WindowId, who: &str, what: &str, proposal: &Path, then: impl FnOnce(&mut App, Option<PathBuf>) + 'static) {
        let form = super::line::Form::Line { secret: false, files: true };
        let name = proposal.file_name().unwrap_or_default().to_os_string();
        self.ask(Err(window), who, what, form, &proposal.display().to_string(), move |app, answer| {
            let Some(answer) = answer.filter(|a| !a.trim().is_empty()) else { return then(app, None) };
            let path = config::resolve(&answer, None);
            let path = if path.is_dir() { path.join(name) } else { path };
            let path = std::path::absolute(&path).unwrap_or(path);
            app.ask_replace(window, path, then);
        });
    }

    /// Asks first if there is such a file already.
    pub fn ask_replace(&mut self, window: WindowId, path: PathBuf, then: impl FnOnce(&mut App, Option<PathBuf>) + 'static) {
        // Also if it only leads to something that does not exist.
        if path.symlink_metadata().is_err() {
            return then(self, Some(path));
        }
        let choice = super::line::choice(&[('y', "yes", ""), ('n', "no", "no")]);
        self.ask(Err(window), "", &format!("{} exists already. Replace it?", path.display()), choice, "", move |app, answer| {
            then(app, answer.filter(|a| a != "no").map(|_| path));
        });
    }

    fn close_empty_tab(&mut self, view: ViewId) {
        let is_empty = self.tabs.get(&view).is_some_and(|t| t.opener.is_some() && self.backend.history(view).entries.iter().all(|(u, _)| u.is_empty() || u == "about:blank"));
        if is_empty {
            self.close_tab(view);
        }
    }

    fn start_download(&mut self, id: u64, path: &Path) {
        let path = std::path::absolute(path).unwrap_or(path.into());
        if let Some(d) = path.parent()
            && let Err(e) = fs::create_dir_all(d)
        {
            self.error(format!("{}: {e}", d.display()));
            return self.cancel_download(id);
        }
        if let Some(d) = self.downloads.iter_mut().find(|d| d.id == id) {
            d.path = path.clone();
            d.state = DownloadState::Running;
        }
        self.backend.download(id, Some(&path.display().to_string()));
    }

    fn cancel_download(&mut self, id: u64) {
        self.downloads.retain(|d| d.id != id || d.state != DownloadState::Waiting);
        self.backend.download(id, None);
    }

    pub fn download_changed(&mut self, id: u64, state: DownloadState, received: u64) {
        let Some(d) = self.downloads.iter_mut().find(|d| d.id == id) else { return };
        d.received = received;
        if d.state == state || state == DownloadState::Waiting {
            return;
        }
        d.state = state.clone();
        let (name, path) = (d.name.clone(), d.path.display().to_string());
        match state {
            DownloadState::Done => self.message(format!("downloaded {path}")),
            DownloadState::Cancelled => self.message(format!("cancelled the download of {name}")),
            DownloadState::Failed(e) => self.error(format!("the download of {name} has failed: {e}")),
            _ => {}
        }
    }

    pub fn download_cancel(&mut self, number: Option<usize>) -> Result<(), String> {
        let running = |d: &&Download| d.state == DownloadState::Running;
        let found = match number {
            Some(n) => self.downloads.get(n.wrapping_sub(1)).filter(running),
            None => self.downloads.iter().rev().find(running),
        };
        let id = found.ok_or("there is no such download that is still running")?.id;
        self.backend.download(id, None);
        Ok(())
    }

    /// The file that was downloaded last.
    pub fn last_download(&self) -> Option<&Path> {
        self.downloads.iter().rev().find(|d| d.state == DownloadState::Done).map(|d| d.path.as_path())
    }

    // ---- Changes by the user, from wherever ----

    /// To be called after every change of rules, lists or bookmarks.
    pub fn changed_by_user(&mut self) {
        self.write_files();
        self.save_soon();
        self.sync_soon();
    }

    pub fn save_soon(&mut self) {
        if std::mem::replace(&mut self.files.saving, true) {
            return;
        }
        self.after(Duration::from_millis(500), |app| {
            app.files.saving = false;
            let guard = app.guard.clone();
            app.work(move || {
                let result = guard.engine.save();
                Box::new(move |app| {
                    if let Err(e) = result {
                        app.error(format!("rules and bookmarks could not be saved: {e}"));
                    }
                })
            });
        });
    }

    /// Makes changes of lists and filters effective.
    pub fn compile(&mut self, then: impl FnOnce(&mut App) + Send + 'static) {
        let guard = self.guard.clone();
        self.work(move || {
            guard.engine.compile_if_needed();
            Box::new(then)
        });
    }

    pub fn update_lists(&mut self, wanted: Update) {
        if std::mem::replace(&mut self.files.updating, true) {
            // It may be too late for the one that is running, for example for a new list.
            let other = self.files.update_again.unwrap_or_default();
            self.files.update_again = Some(Update { force: wanted.force || other.force, by_user: wanted.by_user || other.by_user });
            return;
        }
        let guard = self.guard.clone();
        self.work(move || {
            let report = guard.engine.update_lists(&Network, wanted.force);
            guard.engine.compile_if_needed();
            Box::new(move |app| {
                app.files.updating = false;
                let n = report.updated.len();
                for (list, e) in &report.errors {
                    app.messages.push_back((now(), format!("filter list {list}: {e}")));
                }
                if !report.errors.is_empty() && (wanted.by_user || app.guard.engine.is_missing_lists()) {
                    app.error(format!("{} filter lists could not be updated. browser:lists shows why.", report.errors.len()));
                } else if wanted.by_user {
                    app.message(match n {
                        0 => "No filter list is old enough for an update.".into(),
                        n => format!("updated {n} filter list{}", if n == 1 { "" } else { "s" }),
                    });
                }
                app.save_soon();
                if let Some(next) = app.files.update_again.take() {
                    app.update_lists(next);
                }
            })
        });
    }

    /// Looks every hour whether there is something to update.
    pub fn update_regularly(&mut self) {
        if self.config.settings.is("lists.update") {
            self.update_lists(Update::default());
        }
        self.sync_if_due();
        self.save_history();
        self.after(Duration::from_secs(3600), App::update_regularly);
    }

    // ---- Files next to the configuration ----

    /// Reads what was edited, and writes what has changed in another way.
    pub fn read_files(&mut self) {
        let engine = &self.guard.engine;
        let mut errors = Vec::new();
        let (mut changed, mut filters) = (false, false);
        for file in &mut self.files.all {
            match file.read(engine) {
                Ok(true) => {
                    changed = true;
                    filters |= file.kind == Kind::Filters;
                }
                Ok(false) => {}
                Err(e) => errors.push(e),
            }
        }
        for e in errors {
            self.error(e);
        }
        if changed {
            self.save_soon();
            self.sync_soon();
        }
        if filters {
            self.compile(|_| {});
        }
        self.write_files();
    }

    fn dark_file(&self) -> PathBuf {
        self.paths.config.with_file_name("dark.css")
    }

    /// Takes over the settings for dark pages and the style of the user.
    pub fn read_dark(&mut self) {
        let own = fs::read(self.dark_file()).unwrap_or_default();
        if self.guard.set_dark(Dark::new(&self.config.settings, &String::from_utf8_lossy(&own))) {
            self.darken();
        }
    }

    /// Changes pages that are open already.
    pub fn darken(&mut self) {
        let views: Vec<(ViewId, String)> = self.tabs.iter().filter(|(_, t)| guard::is_web(&t.url)).map(|(v, t)| (*v, t.url.clone())).collect();
        for (view, page) in views {
            for (i, frame) in self.backend.frames(view).into_iter().enumerate() {
                let document = if guard::is_web(&frame.url) { &frame.url } else { &page };
                self.ask_page(view, i, &format!("br.darken({})", self.guard.dark_style(&page, document)), |_, _| {});
            }
        }
    }

    /// Notices changes from now on.
    pub fn watch_files(&mut self) {
        let real = |p: &PathBuf| fs::canonicalize(p).unwrap_or(p.clone());
        let all: Vec<PathBuf> = [&self.paths.config, &self.dark_file()].into_iter().chain(self.files.all.iter().map(|f| &f.path)).flat_map(|p| [p.clone(), real(p)]).collect();
        let directories: BTreeSet<PathBuf> = all.iter().filter_map(|p| p.parent()).map(Path::to_path_buf).collect();
        self.files.config = fs::read(&self.paths.config).ok();
        let remote = self.remote();
        let directories: Vec<PathBuf> = directories.into_iter().collect();
        let result = crate::system::watch(&directories, move |path| {
            if all.contains(&path) {
                remote.run(App::files_changed);
            }
        });
        if let Err(e) = result {
            self.error(format!("changes of files are not noticed: {e}"));
        }
    }

    fn files_changed(&mut self) {
        if std::mem::replace(&mut self.files.changed, true) {
            return;
        }
        // Some programs write in several steps.
        self.after(Duration::from_millis(100), |app| {
            app.files.changed = false;
            let config = fs::read(&app.paths.config).ok();
            if config.is_some() && config != app.files.config {
                app.reload_config();
            }
            app.read_dark();
            app.read_files();
        });
    }

    /// To be called after the browser has read or written the configuration itself.
    pub fn config_seen(&mut self) {
        self.files.config = fs::read(&self.paths.config).ok();
    }

    pub fn write_files(&mut self) {
        let engine = &self.guard.engine;
        let errors: Vec<String> = self.files.all.iter_mut().filter_map(|f| f.write(engine).err()).collect();
        for e in errors {
            self.error(e);
        }
    }

    /// Where a file is that can be edited.
    pub fn file_of(&self, what: &str) -> Option<PathBuf> {
        match what {
            "config" => return Some(self.paths.config.clone()),
            "dark" => return Some(self.dark_file()),
            _ => {}
        }
        self.files.all.iter().find(|f| f.kind.name() == what).map(|f| f.path.clone())
    }

    /// Opens a file in the editor and waits for its end.
    pub fn edit_file(&mut self, path: PathBuf, then: impl FnOnce(&mut App, &Path) + 'static) {
        let editor = self.set("editor").to_string();
        let words = match crate::language::words(&editor) {
            Ok(w) => w,
            Err(e) => return self.error(format!("editor: {e}")),
        };
        let name = path.display().to_string();
        let mut words: Vec<String> = words.iter().map(|w| w.expand(&|v| (v == "file").then(|| name.clone()))).collect();
        if !editor.contains("{file}") {
            words.push(name);
        }
        let program = crate::programs::Program { words, ..Default::default() };
        self.run_program(program, move |app, result| {
            if let Err(e) = result {
                app.error(format!("the setting editor: {e}"));
            }
            then(app, &path);
        });
    }

    /// Everything after changes that came from other devices.
    pub fn changed_by_others(&mut self, collections: &[String]) {
        self.write_files();
        self.save_soon();
        if affects_filters(collections) {
            self.update_lists(Update::default());
        }
    }

    // ---- Session ----

    pub fn save_session(&mut self) {
        let windows: Vec<Value> = self
            .windows
            .values()
            .filter(|w| !w.private)
            .map(|w| {
                let tabs: Vec<Value> = w.tabs.iter().filter_map(|v| self.tabs.get(v)).filter(|t| !t.address().is_empty()).map(|t| json!([t.address(), t.title])).collect();
                json!({"tabs": tabs, "current": w.tabs.iter().position(|v| *v == w.current)})
            })
            .collect();
        if let Err(e) = config::write(&self.paths.data.join("session"), json!(windows).to_string().as_bytes()) {
            eprintln!("session: {e}");
        }
    }

    /// Opens the tabs of the last time. The file is only used once.
    pub fn restore_session(&mut self) -> bool {
        let path = self.paths.data.join("session");
        let text = fs::read(&path).unwrap_or_default();
        let _ = fs::remove_file(path);
        let all: Vec<Value> = serde_json::from_slice(&text).unwrap_or_default();
        let mut done = false;
        for w in all {
            let tabs: Vec<(&str, &str)> = w["tabs"].as_array().into_iter().flatten().filter_map(|t| Some((t[0].as_str()?, t[1].as_str()?))).collect();
            if tabs.is_empty() {
                continue;
            }
            let window = self.open_window(false);
            let views: Vec<ViewId> = tabs
                .iter()
                .map(|(url, title)| {
                    let view = self.open_tab(window, None, true);
                    let tab = self.tabs.get_mut(&view).expect("new");
                    tab.later = Some(url.to_string());
                    tab.title = title.to_string();
                    view
                })
                .collect();
            let current = w["current"].as_u64().unwrap_or(0) as usize;
            self.select(views[current.min(views.len() - 1)]);
            done = true;
        }
        done
    }

    pub fn load_history(&mut self) {
        let days = self.config.settings.number("history.days");
        let path = self.paths.data.join("history");
        if days == 0.0 {
            let _ = fs::remove_file(path);
            return;
        }
        let oldest = now().saturating_sub((days * 86400.0) as u64);
        for line in fs::read_to_string(path).unwrap_or_default().lines() {
            let mut parts = line.splitn(3, '\t');
            if let (Some(time), Some(url)) = (parts.next().and_then(|t| t.parse().ok()), parts.next())
                && time >= oldest
            {
                self.visited.push((time, url.into(), parts.next().unwrap_or("").into()));
            }
        }
    }

    pub fn save_history(&self) {
        if self.config.settings.number("history.days") > 0.0 {
            let text: String = self.visited.iter().map(|(time, url, title)| format!("{time}\t{url}\t{}\n", title.replace(['\t', '\n'], " "))).collect();
            if let Err(e) = config::write(&self.paths.data.join("history"), text.as_bytes()) {
                eprintln!("history: {e}");
            }
        }
    }

    /// Warns if the distribution has forgotten the engine.
    pub fn check_age(&mut self) {
        let max = self.config.settings.number("engine.max-age");
        let version = self.backend.versions();
        let path = self.paths.data.join("engine");
        let name = format!("{} {}", version.engine, version.security);
        let text = fs::read_to_string(&path).unwrap_or_default();
        let since = text.lines().next().filter(|l| *l == name).and_then(|_| text.lines().nth(1)?.parse::<u64>().ok());
        let Some(since) = since else {
            let _ = config::write(&path, format!("{name}\n{}\n", now()).as_bytes());
            return;
        };
        let days = now().saturating_sub(since) / 86400;
        if max > 0.0 && days as f64 > max {
            self.error(format!("QtWebEngine {name} has not been updated for {days} days. Every month, security holes become known that it may still have."));
        }
    }
}

/// Deletes what the engine writes down apart from what sites have stored: links that were visited,
/// servers and how to reach them, and remains in databases. Only while the engine is not running.
/// Cookies are otherwise deleted one by one, and nothing remains of them.
pub fn tidy(directory: &Path, keeps_storage: bool, keeps_cookies: bool) -> std::io::Result<()> {
    const STORAGE: [&str; 6] = ["Local Storage", "IndexedDB", "WebStorage", "Service Worker", "File System", "databases"];
    let entries = match fs::read_dir(directory) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        all => all?,
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_str().is_some_and(|n| (keeps_cookies && n.starts_with("Cookies")) || (keeps_storage && STORAGE.contains(&n))) {
            continue;
        }
        if entry.file_type()?.is_dir() { fs::remove_dir_all(entry.path())? } else { fs::remove_file(entry.path())? }
    }
    Ok(())
}

/// Keeps the engine from writing down visited links, for which it has no setting: there is a
/// directory where it wants to have a file.
pub fn refuse_visited_links(directory: &Path) -> std::io::Result<()> {
    fs::create_dir_all(directory.join("Visited Links"))
}

/// The same path, or with a number if there is such a file.
fn unused(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let end = path.extension().map_or(String::new(), |e| format!(".{}", e.to_string_lossy()));
    let others = (2..).map(|n| path.with_file_name(format!("{stem}-{n}{end}")));
    std::iter::once(path.to_path_buf()).chain(others).find(|p| p.symlink_metadata().is_err()).expect("there are enough numbers")
}

pub fn bytes(n: u64) -> String {
    match n {
        0..10_000 => format!("{n} B"),
        10_000..10_000_000 => format!("{} kB", n / 1000),
        _ => format!("{} MB", n / 1_000_000),
    }
}

// ---- Files that are another form of what the core stores ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Bookmarks,
    Rules,
    Filters,
}

const HEADERS: [(Kind, &str); 3] = [
    (
        Kind::Bookmarks,
        "# Bookmarks: an address, then a title. [Folder] or [Folder/Another one] begins a folder.\n# The browser notices changes at once. See also browser-bookmarks help.\n",
    ),
    (
        Kind::Rules,
        "# What sites may do. Either \"source destination type action\", as in uBlock Origin, or\n# \"switch: host value\". The browser notices changes at once. browser:site explains more.\n",
    ),
    (Kind::Filters, ""),
];

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Bookmarks => "bookmarks",
            Self::Rules => "rules",
            Self::Filters => "filters",
        }
    }

    fn text(self, engine: &Engine) -> String {
        let store = engine.store();
        match self {
            Self::Bookmarks => Outline::from_store(&store).to_string(),
            Self::Rules => store.rules_text(),
            Self::Filters => store.user_filters(),
        }
    }

    fn put(self, engine: &Engine, text: &str) -> Result<(), (usize, String)> {
        let result = match self {
            Self::Bookmarks => engine.set_bookmarks_text(text),
            Self::Rules => engine.set_rules_text(text),
            Self::Filters => {
                engine.set_user_filters(text);
                Ok(())
            }
        };
        result.map_err(|errors| {
            let error = serde_json::to_value(&errors[0]).unwrap_or_default();
            (error["line"].as_u64().unwrap_or(0) as usize, error["message"].as_str().unwrap_or("").into())
        })
    }

    /// Without comments, to see whether anything else has changed.
    fn bare(self, text: &str) -> String {
        match self {
            // Comments are filters, too.
            Self::Filters => text.into(),
            _ => text.lines().filter(|l| !l.trim_start().starts_with('#')).map(|l| format!("{l}\n")).collect(),
        }
    }

    /// What `after` has changed compared to `before`, applied to `other`.
    fn merge(self, before: &str, after: &str, other: &str) -> String {
        if self == Self::Bookmarks
            && let (Ok(before), Ok(after), Ok(mut now)) = (Outline::parse(before), Outline::parse(after), Outline::parse(other))
        {
            now.merge(&before, &after);
            return now.to_string();
        }
        let (before, after): (BTreeSet<&str>, BTreeSet<&str>) = (before.lines().collect(), after.lines().collect());
        let kept = other.lines().filter(|l| after.contains(l) || !before.contains(l));
        let known: BTreeSet<&str> = other.lines().collect();
        let new = after.iter().copied().filter(|l| !before.contains(l) && !known.contains(l));
        kept.chain(new).map(|l| format!("{l}\n")).collect()
    }
}

struct File {
    kind: Kind,
    path: PathBuf,
    /// What the browser has written last, to tell what was edited since then.
    copy: PathBuf,
    written: Option<String>,
    /// The last content with a mistake, which is reported only once, and not overwritten.
    wrong: Option<String>,
}

fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

impl File {
    /// Takes over what was edited. Returns whether there was something.
    fn read(&mut self, engine: &Engine) -> Result<bool, String> {
        let Some(text) = read(&self.path)? else { return Ok(false) };
        if self.written.is_none() {
            self.written = read(&self.copy)?;
        }
        if self.written.as_ref() == Some(&text) {
            self.wrong = None;
            return Ok(false);
        }
        if self.wrong.as_ref() == Some(&text) {
            return Ok(false);
        }
        let now = self.kind.text(engine);
        let bare = self.kind.bare(&text);
        let new = match &self.written {
            // The browser has changed something, too, for example with data of another device.
            Some(w) if self.kind.bare(w) != now && self.kind.bare(w) != bare => self.kind.merge(&self.kind.bare(w), &bare, &now),
            Some(w) if self.kind.bare(w) == bare => now.clone(),
            // A file from somewhere else, for example another computer, when nothing is there yet.
            None if !now.is_empty() => self.kind.merge("", &bare, &now),
            _ => text.clone(),
        };
        if let Err((line, message)) = self.kind.put(engine, &new) {
            self.wrong = Some(text);
            return Err(format!("{}:{line}: {message}. Until this is corrected, nothing in this file counts.", self.path.display()));
        }
        self.wrong = None;
        self.keep(text);
        Ok(self.kind.text(engine) != now)
    }

    fn keep(&mut self, text: String) {
        if let Err(e) = config::write(&self.copy, text.as_bytes()) {
            eprintln!("{}: {e}", self.copy.display());
        }
        self.written = Some(text);
    }

    /// Writes what the browser knows, with the comments that were there.
    fn write(&mut self, engine: &Engine) -> Result<(), String> {
        let fail = |e: std::io::Error| format!("{}: {e}", self.path.display());
        let now = self.kind.text(engine);
        // Nothing to write is no reason to make a file.
        if now.is_empty() && self.written.is_none() && !self.path.exists() {
            return Ok(());
        }
        let _lock = files::lock(&self.path).map_err(fail)?;
        let old = read(&self.path)?;
        if self.wrong.is_some() || (old.is_some() && old != self.written) {
            // Somebody has just edited it. This will be read first.
            return Ok(());
        }
        let old = old.unwrap_or_else(|| HEADERS.iter().find(|(k, _)| *k == self.kind).map_or(String::new(), |(_, h)| if h.is_empty() { String::new() } else { format!("{h}\n") }));
        if self.kind.bare(&old).trim() == now.trim() && self.written.is_some() {
            return Ok(());
        }
        let new = if self.kind == Kind::Filters { now } else { keep_comments(&old, &now) };
        config::write(&self.path, new.as_bytes()).map_err(fail)?;
        self.keep(new);
        Ok(())
    }
}

pub struct Files {
    all: Vec<File>,
    /// The configuration when it was read or written last.
    config: Option<Vec<u8>>,
    /// Whether they are about to be read.
    changed: bool,
    saving: bool,
    pub updating: bool,
    /// Whether to update them once more afterwards, and even if they are not old.
    pub update_again: Option<Update>,
}

impl Files {
    pub fn new(paths: &Paths) -> Self {
        let directory = paths.config.parent().unwrap_or(Path::new("")).to_path_buf();
        let file = |kind: Kind| File {
            kind,
            path: directory.join(kind.name()),
            copy: paths.data.join(format!("{}.last", kind.name())),
            written: None,
            wrong: None,
        };
        Self { all: HEADERS.iter().map(|(k, _)| file(*k)).collect(), config: None, changed: false, saving: false, updating: false, update_again: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::file_name;

    #[test]
    fn names_of_files() {
        assert_eq!(file_name("../../.bashrc"), "_.._.bashrc");
        assert_eq!((file_name(".profile"), file_name(" "), file_name("a\nb")), ("profile".into(), "download".into(), "a_b".into()));
        let directory = std::env::temp_dir().join(format!("browser-names-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("a.tar.gz"), "").unwrap();
        fs::write(directory.join("b"), "").unwrap();
        assert_eq!(unused(&directory.join("a.tar.gz")), directory.join("a.tar-2.gz"));
        assert_eq!((unused(&directory.join("b")), unused(&directory.join("c"))), (directory.join("b-2"), directory.join("c")));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn engine_leaves_no_traces() {
        let directory = std::env::temp_dir().join(format!("browser-tidy-{}", std::process::id()));
        tidy(&directory, false, false).unwrap();
        refuse_visited_links(&directory).unwrap();
        let fill = || {
            for d in ["Local Storage", "IndexedDB", "blob_storage"] {
                fs::create_dir_all(directory.join(d)).unwrap();
                fs::write(directory.join(d).join("x"), "").unwrap();
            }
            for f in ["Cookies", "Cookies-journal", "TransportSecurity", "Network Persistent State"] {
                fs::write(directory.join(f), "").unwrap();
            }
            std::os::unix::fs::symlink("/etc", directory.join("link")).unwrap();
        };
        let left = || {
            let mut all: Vec<_> = fs::read_dir(&directory).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            all.sort();
            all
        };
        fill();
        tidy(&directory, true, true).unwrap();
        assert_eq!(left(), ["Cookies", "Cookies-journal", "IndexedDB", "Local Storage"]);
        fill();
        tidy(&directory, false, true).unwrap();
        assert_eq!(left(), ["Cookies", "Cookies-journal"]);
        tidy(&directory, false, false).unwrap();
        assert!(left().is_empty());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn files_and_store() {
        let directory = std::env::temp_dir().join(format!("browser-files-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        let paths = Paths { config: directory.join("config/config"), data: directory.join("data"), runtime: directory.clone() };
        let engine = Engine::open(&paths.data.join("rules"), &[]).unwrap();
        let mut all = Files::new(&paths).all;
        let file = &mut all[0];
        let get = |name: &str| fs::read_to_string(directory.join("config").join(name)).unwrap();
        let put = |name: &str, text: &str| fs::write(directory.join("config").join(name), text).unwrap();
        let add = |title: &str| {
            let edit = serde_json::from_value(json!({"op": "add", "title": title, "url": format!("https://{title}.example/")})).unwrap();
            engine.edit_bookmarks(&edit).unwrap();
        };

        // Without bookmarks, there is no file.
        file.write(&engine).unwrap();
        assert!(!directory.join("config/bookmarks").exists());
        add("a");
        file.write(&engine).unwrap();
        assert!(get("bookmarks").starts_with("# Bookmarks") && get("bookmarks").ends_with("\n\nhttps://a.example/ a\n"));
        // Edited by hand.
        put("bookmarks", "# my comment\nhttps://a.example/ A\nhttps://b.example/ B\n");
        assert_eq!(file.read(&engine), Ok(true));
        assert_eq!(file.read(&engine), Ok(false));
        file.write(&engine).unwrap();
        assert_eq!(get("bookmarks"), "# my comment\nhttps://a.example/ A\nhttps://b.example/ B\n");
        // Changed on both sides, and the browser was not running then.
        add("c");
        put("bookmarks", "# my comment\nhttps://b.example/ B\nhttps://d.example/ D\n");
        let mut again = Files::new(&paths).all;
        let file = &mut again[0];
        file.write(&engine).unwrap();
        assert!(!get("bookmarks").contains("c.example"));
        assert_eq!(file.read(&engine), Ok(true));
        file.write(&engine).unwrap();
        assert_eq!(get("bookmarks"), "# my comment\nhttps://b.example/ B\nhttps://c.example/ c\nhttps://d.example/ D\n");
        // Mistakes are reported once, and nothing is overwritten.
        put("bookmarks", "nonsense\n");
        assert!(file.read(&engine).unwrap_err().contains("bookmarks:1: "));
        assert_eq!(file.read(&engine), Ok(false));
        add("e");
        file.write(&engine).unwrap();
        assert_eq!(get("bookmarks"), "nonsense\n");
        put("bookmarks", "https://f.example/ F\n");
        assert_eq!(file.read(&engine), Ok(true));
        file.write(&engine).unwrap();
        // "b", "c" and "d" were removed by hand, "e" was not.
        assert_eq!(get("bookmarks"), "https://e.example/ e\nhttps://f.example/ F\n");

        // Rules and filters.
        put("rules", "# why\na.example b.example * block\ncookies: a.example allow\n");
        put("filters", "! comment\n||x.example^\n");
        for file in &mut again[1..] {
            assert_eq!(file.read(&engine), Ok(true));
            file.write(&engine).unwrap();
        }
        assert_eq!(engine.store().user_filters(), "! comment\n||x.example^\n");
        engine.apply(&[browser_core::store::Change::new("switch", "cookies: a.example", "block")]).unwrap();
        again[1].write(&engine).unwrap();
        assert!(get("rules").contains("cookies: a.example block") && get("rules").contains("# why"), "{}", get("rules"));
        fs::remove_dir_all(directory).unwrap();
    }
}
