//! What the commands do.

use super::data::Update;
use super::{App, Window};
use crate::backend::{SaveFormat, ViewId, WindowId};
use crate::config::{self, Config};
use crate::guard::{self, is_web};
use crate::keys::{self, Mode};
use crate::language::{self, Ready};
use crate::programs::Program;
use crate::settings::{self, Settings};
use browser_core::store::Change;
use browser_core::{bookmarks, host, switches};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

type Result<T = ()> = std::result::Result<T, String>;

const ZOOM: [u32; 15] = [30, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 300];

/// What programs get in their environment, as `BROWSER_URL` and so on.
pub const VARIABLES: [&str; 7] = ["url", "title", "host", "selection", "link", "hover", "count"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Here,
    Tab,
    Background,
    Window,
    Private,
}

/// The words of a command for another program.
fn program(command: &str, value: language::Variables) -> Result<Vec<String>> {
    let mut words: Vec<String> = Vec::new();
    for word in language::words(command)? {
        let text = word.expand(value);
        // Titles, selected texts and names of hosts are up to the page.
        if text.starts_with('-') && word.begins_with_value() && !words.iter().any(|w| w == "--") {
            let program = words.first().map_or("the program", String::as_str);
            return Err(format!("{program} could take \"{text}\" for an option. If it supports that, write -- in front of the value"));
        }
        words.push(text);
    }
    Ok(words)
}

fn place(call: &Ready, usual: Place) -> Place {
    [("private", Place::Private), ("window", Place::Window), ("background", Place::Background), ("tab", Place::Tab), ("here", Place::Here)]
        .into_iter()
        .find(|(name, _)| call.is(name))
        .map_or(usual, |(_, p)| p)
}

/// Whether a line uses what is selected, itself or through an alias. Programs find it in their
/// environment.
pub fn needs_selection(line: &str, aliases: &BTreeMap<String, String>, depth: usize) -> bool {
    let mut words = line.trim_start_matches(':').split_whitespace().peekable();
    // What those contain is for later.
    if matches!(words.peek(), Some(&("alias" | "bind"))) {
        return false;
    }
    line.contains("{selection}") || line.contains("BROWSER_SELECTION") || (depth < 9 && words.filter_map(|w| aliases.get(w)).any(|text| needs_selection(text, aliases, depth + 1)))
}

impl App {
    /// Runs a line of commands and reports what is wrong, which does not include that there was nothing
    /// to do.
    pub fn run(&mut self, window: WindowId, line: &str, count: Option<u32>) {
        match self.run_with(window, line, count, &[]) {
            Err(e) if !e.is_empty() => self.error(e),
            _ => {}
        }
    }

    /// The same with further values for `{…}`.
    pub fn run_with(&mut self, window: WindowId, line: &str, count: Option<u32>, values: &[(&str, String)]) -> Result {
        // The selection has to be fetched from the page first.
        if !values.iter().any(|(n, _)| *n == "selection") && needs_selection(line, &self.config.aliases, 0) {
            let line = line.to_string();
            let mut values: Vec<(String, String)> = values.iter().map(|(n, v)| (n.to_string(), v.clone())).collect();
            self.with_selection(window, move |app, text| {
                values.push(("selection".into(), text));
                let values: Vec<(&str, String)> = values.iter().map(|(n, v)| (n.as_str(), v.clone())).collect();
                if let Err(e) = app.run_with(window, &line, count, &values) {
                    app.error(e);
                }
            });
            return Ok(());
        }
        let mut failed = None;
        for call in language::parse(line, &self.config.aliases)? {
            match (call.otherwise, failed.take()) {
                (true, None) => continue,
                (false, Some(e)) => return Err(e),
                _ => {}
            }
            let window = if self.windows.contains_key(&window) { window } else { self.active };
            let ready = call.expand(&|name| values.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone()).or_else(|| self.value(window, name, count)), count, &self.config.aliases);
            // Without a text, there is nothing that the user should be told.
            failed = self.execute(window, &ready, values).err().map(|e| if e.is_empty() || e.starts_with(ready.name) { e } else { format!("{}: {e}", ready.name) });
            if self.quitting {
                break;
            }
        }
        failed.map_or(Ok(()), Err)
    }

    fn execute(&mut self, w: WindowId, call: &Ready, values: &[(&str, String)]) -> Result {
        let view = self.current(w).ok_or("there is no page");
        let first = call.argument(0).unwrap_or("");
        let rest = call.rest.as_str();
        match call.name {
            // Pages.
            "open" => {
                let url = if rest.trim().is_empty() { self.start_page() } else { self.address(rest)? };
                // Something copied from elsewhere would run as the page that is open.
                if language::is_script(&url) && !call.is_script {
                    return Err("this is a script and not an address. To run it nevertheless, type it after open".into());
                }
                self.open(w, &url, place(call, Place::Here))?;
            }
            "home" => {
                let url = self.start_page();
                self.open(w, &url, place(call, Place::Here))?;
            }
            "back" | "forward" => self.go(w, call)?,
            "reload" => {
                let view = view?;
                match self.tabs[&view].failed.clone() {
                    Some((url, _)) => self.load(view, &url),
                    None => self.backend.reload(view, call.is("force")),
                }
            }
            "stop" => self.backend.stop(view?),
            "up" => {
                let url = up(&self.url(w)?, call.times()).ok_or("this address has nothing above it")?;
                self.open(w, &url, place(call, Place::Here))?;
            }
            "increment" | "decrement" => {
                let by: i64 = match call.argument(0) {
                    Some(n) => n.parse().map_err(|_| format!("\"{n}\" is not a number"))?,
                    None => call.times().into(),
                };
                let url = increment(&self.url(w)?, if call.name == "increment" { by } else { -by }).ok_or("there is no number in this address")?;
                self.open(w, &url, place(call, Place::Here))?;
            }
            "save" => self.save(w, call)?,
            "print" => self.print(w, rest)?,
            "download" => {
                let url = if rest.trim().is_empty() { self.url(w)? } else { self.address(rest)? };
                self.backend.fetch(view?, &url, "");
            }
            "view-source" => {
                let view = view?;
                let url = format!("view-source:{}", self.url(w)?);
                let new = self.open_tab(w, Some(view), false);
                self.load(new, &url);
            }
            "inspect" => {
                let view = view?;
                let tools = self.open_tab(w, Some(view), false);
                self.backend.inspect(view, tools);
            }
            "zoom" => self.zoom(w, call)?,
            "find" => {
                let view = view?;
                let text = rest.to_string();
                let exact = text.chars().any(char::is_uppercase);
                self.backend.find(view, &text, call.is("backward"), exact);
                let tab = self.tabs.get_mut(&view).expect("current");
                tab.found = None;
                tab.searched = (!text.is_empty()).then_some((text, call.is("backward")));
            }
            "find-next" | "find-previous" => {
                let view = view?;
                let (text, backward) = self.tabs[&view].searched.clone().ok_or("nothing was searched for yet")?;
                let exact = text.chars().any(char::is_uppercase);
                for _ in 0..call.times().min(100) {
                    self.backend.find(view, &text, backward != (call.name == "find-previous"), exact);
                }
            }
            "scroll" => self.scroll(w, first, call.count)?,
            "js" => self.run_js(w, rest, call.is("page"), call.is("frames"), call.is("show"))?,

            // Tabs and windows.
            "tab-close" => {
                let n = match call.argument(0) {
                    Some(n) => Some(n.parse().map_err(|_| format!("\"{n}\" is not the number of a tab"))?),
                    None => call.count,
                };
                let view = match n {
                    Some(n) => *self.window(w)?.tabs.get((n as usize).wrapping_sub(1)).ok_or("there is no such tab")?,
                    None => view?,
                };
                self.close_tab(view);
            }
            "tab-next" => self.step(w, i64::from(call.times()))?,
            "tab-previous" => self.step(w, -i64::from(call.times()))?,
            "tab-select" => self.tab_select(w, rest, call.count)?,
            "tab-move" => self.tab_move(w, call)?,
            "tab-clone" => {
                let url = self.tabs[&view?].address().to_string();
                self.open(w, &url, place(call, Place::Tab))?;
            }
            "tab-only" => {
                let view = view?;
                let tabs = self.window(w)?.tabs.clone();
                let at = tabs.iter().position(|t| *t == view).unwrap_or(0);
                let (left, right) = (call.is("left"), call.is("right"));
                for (i, tab) in tabs.iter().enumerate() {
                    if i != at && (left == right || (left && i < at) || (right && i > at)) {
                        self.close_tab(*tab);
                    }
                }
            }
            "tab-reopen" => {
                let (url, _) = self.closed.pop().ok_or("no tab was closed")?;
                // Closed tabs are never from private windows, so they do not belong there.
                let w = if self.window(w)?.private { self.open_window(false) } else { w };
                let new = self.open_tab(w, None, false);
                self.load(new, &url);
            }
            "tab-detach" => {
                let view = view?;
                if self.window(w)?.tabs.len() < 2 {
                    return Err("this is the only tab".into());
                }
                let new = self.open_window(self.window(w)?.private);
                self.move_tab(view, new);
            }
            "tab-mute" => {
                let view = view?;
                let tab = self.tabs.get_mut(&view).expect("current");
                tab.muted = !tab.muted;
                self.backend.mute(view, tab.muted);
            }
            "window-close" => self.close_window(w),
            "fullscreen" => {
                let w_ = self.window_mut(w)?;
                w_.fullscreen = !w_.fullscreen;
                let on = w_.fullscreen;
                self.backend.fullscreen(w, on);
            }
            "quit" => self.quit(call.is("save")),

            // Without a mouse.
            "hint" => self.start_hints(w, first, rest, call.is("rapid"))?,
            "insert" => self.set_mode(w, Mode::Insert),
            "mode" => match Mode::from_name(first) {
                Some(mode @ (Mode::Normal | Mode::Insert | Mode::Pass)) => self.set_mode(w, mode),
                _ => return Err(format!("\"{first}\" is not normal, insert or pass")),
            },
            "prompt" => self.open_prompt(w, call.option("fixed").unwrap_or(""), call.option("label"), rest),
            "press" => self.press(w, keys::parse(first)?)?,
            "keys" => {
                let typed = keys::parse(first)?;
                if self.typing.iter().any(|t| t == first) {
                    return Err(format!("{first} leads to itself"));
                }
                self.typing.push(first.into());
                for key in typed {
                    self.type_key(w, key);
                }
                self.typing.pop();
            }
            "focus-input" => self.focus_input(w, call.times())?,
            "edit-text" => self.edit_text(w)?,
            "escape" if call.is("empty") || call.is("unchanged") => {
                let prompt = self.window(w)?.prompt.as_ref();
                if !prompt.is_some_and(|p| (call.is("empty") && p.is_empty()) || (call.is("unchanged") && p.is_unchanged())) {
                    return Err(String::new());
                }
                // Whoever deletes everything by holding a key does not want to leave.
                if !self.held {
                    self.escape(w);
                }
            }
            "escape" => self.escape(w),
            "accept" => self.accept(w),
            "complete" => {
                let page = (self.config.settings.number("completion.lines") as i32).max(1);
                let step = match first {
                    "next" => 1,
                    "previous" => -1,
                    "page-down" => page,
                    "page-up" => -page,
                    _ => return Err(format!("unknown direction \"{first}\"")),
                };
                self.complete(w, step);
            }
            "recall" => self.recall(w, first != "newer"),
            "line" => self.edit_line(w, first, call.is("select"), call.is("spaces"))?,

            // Text.
            "yank" => self.yank(w, rest, call.is("primary"))?,
            "text" => {
                if !crate::commands::TEXT.contains(&first) {
                    return Err(format!("unknown action \"{first}\""));
                }
                self.backend.edit(view?, first);
            }
            "fill" => self.fill(w)?,
            "store" => self.store_form(w, call.is("update"), call.option("info"))?,

            // Sites.
            "site" => self.site(w, call)?,
            "rule" => self.rule(rest, call.is("keep"))?,
            "trust" => self.trust(w, call.is("keep"))?,
            "keep-changes" => {
                self.guard.engine.keep_temporary();
                self.changed_by_user();
                self.message("all changes of sites are permanent now");
            }
            "forget-changes" => {
                self.guard.engine.clear_temporary();
                self.message("temporary changes of sites are taken back");
            }
            "edit" => {
                let path = self.file_of(first).ok_or_else(|| format!("unknown file \"{first}\""))?;
                // The editor should not begin with nothing.
                self.write_files();
                if first == "dark" && !path.exists() {
                    let text = crate::dark::template(self.set("dark.style"));
                    config::write(&path, text.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
                }
                self.edit_file(path, |app, path| {
                    if path == app.paths.config { app.reload_config() } else { app.read_files() }
                    app.read_dark();
                });
            }
            "lists-update" => {
                self.message("updating filter lists");
                self.update_lists(Update { force: call.is("force"), by_user: true });
            }
            "list" => {
                let value = match call.argument(1).unwrap_or("") {
                    "on" => serde_json::json!({"on": true}),
                    "off" => serde_json::json!({"on": false}),
                    "default" => serde_json::Value::Null,
                    other => return Err(format!("\"{other}\" is not on, off or default")),
                };
                let is_known = serde_json::to_value(self.guard.engine.list_status()).is_ok_and(|all| all.as_array().is_some_and(|a| a.iter().any(|l| l["id"] == first)));
                if !is_known && !is_web(first) {
                    return Err(format!("there is no list \"{first}\". browser:lists shows all of them; others are added by their address"));
                }
                self.guard.engine.apply(&[Change::new("list", first, value)])?;
                self.changed_by_user();
                self.update_lists(Update::default());
            }
            "clear-data" => {
                let site = self.tab(w).map(|t| guard::site(&t.url));
                self.clear_data(first, site)?;
            }
            "import" => self.import(rest, call.is("replace"))?,
            "export" => {
                let path = config::resolve(rest, None);
                self.ask_replace(w, path, |app, path| {
                    let Some(path) = path else { return };
                    let text = app.guard.engine.store().export();
                    match config::write(&path, text.as_bytes()) {
                        Ok(()) => app.message(format!("written to {}", path.display())),
                        Err(e) => app.error(format!("{}: {e}", path.display())),
                    }
                });
            }

            // Bookmarks.
            "bookmark-add" => self.bookmark_add(w, call)?,
            "bookmark-remove" => {
                let url = if rest.is_empty() { self.url(w)? } else { rest.to_string() };
                let ids: Vec<String> = bookmarks::list(&self.guard.engine.store()).into_iter().filter(|b| b.url.as_deref().is_some_and(|u| u == url || language::address(u).as_ref() == Some(&url))).map(|b| b.id).collect();
                if ids.is_empty() {
                    return Err(format!("{url} is not a bookmark"));
                }
                self.guard.engine.edit_bookmarks(&bookmarks::Edit::Delete { ids })?;
                self.changed_by_user();
                self.message(format!("removed the bookmark {url}"));
            }

            // Synchronisation.
            "sync" => self.sync_now(true)?,
            "sync-connect" => self.sync_connect(w)?,
            "sync-disconnect" => self.sync_disconnect(),
            "sync-share" => self.sync_share(first, call.argument(1).unwrap_or(""))?,

            // Configuration.
            "set" if rest.is_empty() && !call.is("output") => {
                if settings::find(first).is_none() {
                    settings::check(first, "")?;
                }
                self.message(format!("{first} = {}", self.config.settings.shown(first)));
            }
            "source" if call.is("output") => self.run_lines(w, Program::from_text(rest)?),
            "set" | "toggle" | "cycle" | "reset" | "bind" | "unbind" | "alias" | "bar" => self.configure(call)?,
            "source" => {
                let path = config::resolve(rest, self.paths.config.parent());
                let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                for (i, line) in text.lines().enumerate() {
                    let line = line.trim();
                    if !line.is_empty() && !line.starts_with('#') {
                        self.run_with(w, line, None, &[]).map_err(|e| if e.is_empty() { e } else { format!("{}:{}: {e}", path.display(), i + 1) })?;
                    }
                }
            }
            "config-reload" => self.reload_config(),

            // Programs.
            "spawn" => self.spawn_command(w, call, values)?,
            "repeat" => {
                let n: u32 = first.parse().map_err(|_| format!("\"{first}\" is not a number"))?;
                for _ in 0..n.min(1000) {
                    self.run_with(w, rest, None, values)?;
                }
            }
            "again" => {
                let (line, count) = self.last_command.clone().ok_or("nothing was run by keys yet")?;
                self.run_with(w, &line, call.count.or(count), &[])?;
            }
            "later" => {
                let seconds: f64 = first.parse().ok().filter(|n| (0.0..1e9).contains(n)).ok_or_else(|| format!("\"{first}\" is not a number of seconds"))?;
                language::parse(rest, &self.config.aliases)?;
                let line = rest.to_string();
                self.after(Duration::from_secs_f64(seconds), move |app| {
                    let w = if app.windows.contains_key(&w) { w } else { app.active };
                    app.run(w, &line, None);
                });
            }
            "message" => {
                if call.is("error") { self.error(rest) } else { self.message(rest) }
            }
            "get" => match &mut self.output {
                Some(output) => output.lines.push(rest.into()),
                None => self.message(rest),
            },
            "help" => {
                let url = super::show::help(first).ok_or_else(|| format!("there is no command, setting or switch \"{first}\". browser:help lists everything"))?;
                self.open(w, &url, Place::Tab)?;
            }
            "download-cancel" => self.download_cancel(call.argument(0).map(|n| n.parse().map_err(|_| format!("\"{n}\" is not a number"))).transpose()?)?,
            "download-open" => {
                let path = self.last_download().ok_or("no download is finished")?.display().to_string();
                let program = if rest.is_empty() { "xdg-open" } else { rest };
                let mut words: Vec<String> = language::words(program)?.iter().map(|w| w.expand(&|v| (v == "file").then(|| path.clone()))).collect();
                if !program.contains("{file}") {
                    words.push(path);
                }
                self.run_program(Program { words, ..Program::default() }, |app, result| {
                    if let Err(e) = result {
                        app.error(e);
                    }
                });
            }
            other => return Err(format!("{other} is not implemented")),
        }
        Ok(())
    }

    fn window(&self, w: WindowId) -> Result<&Window> {
        self.windows.get(&w).ok_or_else(|| "there is no window".into())
    }

    fn window_mut(&mut self, w: WindowId) -> Result<&mut Window> {
        self.windows.get_mut(&w).ok_or_else(|| "there is no window".into())
    }

    /// The address of the page.
    fn url(&self, w: WindowId) -> Result<String> {
        self.tab(w).map(|t| t.address().to_string()).filter(|u| !u.is_empty()).ok_or_else(|| "there is no page".into())
    }

    // ---- Addresses ----

    /// Makes an address of what somebody has typed: what it is, or that of a search for it.
    pub fn address(&self, typed: &str) -> Result<String> {
        let typed = typed.trim();
        let engines = self.config.settings.family("search.");
        let search = |engine: &str, words: &str| engine.replace("{}", &encode(words));
        if let Some((name, words)) = typed.split_once(' ')
            && let Some(engine) = engines.get(name)
        {
            return Ok(search(engine, words.trim()));
        }
        if let Some(url) = as_address(typed, self.set("open.address")) {
            return Ok(url);
        }
        match self.set("search.default") {
            "" if typed.contains(char::is_whitespace) => Err(format!("\"{typed}\" is no address, and search.default is empty")),
            "" => Ok(format!("https://{typed}")),
            engine if engine.contains("{}") => Ok(search(engine, typed)),
            name => match engines.get(name) {
                Some(engine) => Ok(search(engine, typed)),
                None => Err(format!("cannot search for \"{typed}\": search.default is \"{name}\", but there is no setting search.{name}")),
            },
        }
    }

    fn open(&mut self, w: WindowId, url: &str, place: Place) -> Result {
        if language::is_script(url) {
            if place != Place::Here {
                return Err("a script is for the page that is open".into());
            }
            // Bookmarks can contain scripts. They are for the page, so they run like those of it.
            return self.run_js(w, &percent_decode(&url.trim_start()[11..]), true, false, false);
        }
        // This page is about the one that is open.
        let about = self.url(w).ok().filter(|u| url == "browser:site" && is_web(u)).map(|u| format!("{url}?{}", encode(&u)));
        let url = about.as_deref().unwrap_or(url);
        let view = match place {
            Place::Here => match self.current(w) {
                Some(view) => view,
                None => self.open_in(w, None, false),
            },
            Place::Tab | Place::Background => self.open_in(w, self.current(w), place == Place::Background),
            Place::Window | Place::Private => {
                let private = place == Place::Private || self.windows.get(&w).is_some_and(|w| w.private);
                let new = self.open_window(private);
                self.open_tab(new, None, false)
            }
        };
        self.load(view, url);
        Ok(())
    }

    fn open_in(&mut self, w: WindowId, opener: Option<ViewId>, background: bool) -> ViewId {
        let w = if self.windows.contains_key(&w) { w } else { self.open_window(false) };
        self.open_tab(w, opener, background)
    }

    /// Opens what was given to the program when it was started, or to another one later.
    pub fn open_from_outside(&mut self, url: &str) {
        // Not in a private window, which nobody would expect.
        let normal = |w: &WindowId| self.windows.get(w).is_some_and(|w| !w.private);
        let w = Some(self.active).filter(normal).or_else(|| self.windows.keys().copied().find(normal));
        let w = w.unwrap_or_else(|| self.open_window(false));
        let view = self.open_tab(w, None, false);
        self.load(view, url);
        self.backend.activate(w);
    }

    fn go(&mut self, w: WindowId, call: &Ready) -> Result {
        let view = self.current(w).ok_or("there is no page")?;
        let n = call.times() as i32 * if call.name == "back" { -1 } else { 1 };
        let history = self.backend.history(view);
        // After an error, the page before it is still the current one.
        if self.tabs[&view].failed.is_some() && n < 0 && !call.is("tab") && !call.is("background") {
            let to = history.current as i32 + n + 1;
            if let Some((url, _)) = usize::try_from(to).ok().and_then(|i| history.entries.get(i)).filter(|(u, _)| !u.is_empty() && !u.starts_with("data:")) {
                let url = url.clone();
                self.load(view, &url);
                return Ok(());
            }
        }
        let to = usize::try_from(history.current as i32 + n).ok().and_then(|i| history.entries.get(i));
        let Some((url, _)) = to else {
            return Err(if n < 0 { "this is the first page" } else { "this is the last page" }.into());
        };
        if call.is("tab") || call.is("background") {
            let url = url.clone();
            let new = self.open_tab(w, Some(view), call.is("background"));
            self.load(new, &url);
        } else {
            self.backend.go(view, n);
        }
        Ok(())
    }

    fn save(&mut self, w: WindowId, call: &Ready) -> Result {
        let view = self.current(w).ok_or("there is no page")?;
        let format = match call.option("format") {
            None | Some("complete") => SaveFormat::Complete,
            Some("html") => SaveFormat::Html,
            Some("mhtml") => SaveFormat::Mhtml,
            Some(other) => return Err(format!("unknown format \"{other}\": html, complete or mhtml")),
        };
        if !call.rest.is_empty() {
            let path = std::path::absolute(config::resolve(&call.rest, None)).map_err(|e| e.to_string())?;
            self.ask_replace(w, path, move |app, path| app.save_to(view, path, format));
            return Ok(());
        }
        let name: String = self.tabs[&view].name().chars().map(|c| if c == '/' || c.is_control() { '_' } else { c }).take(100).collect();
        let end = if format == SaveFormat::Mhtml { "mhtml" } else { "html" };
        // The name is from the page, so it is not put into a command.
        let path = config::resolve(self.set("download.directory"), None).join(language::file_name(&format!("{name}.{end}")));
        self.ask_path(w, "", "save the page as", &path, move |app, path| app.save_to(view, path, format));
        Ok(())
    }

    fn save_to(&mut self, view: ViewId, path: Option<PathBuf>, format: SaveFormat) {
        if let Some(path) = path
            && self.tabs.contains_key(&view)
        {
            self.backend.save(view, &path.display().to_string(), format);
            self.message(format!("saving to {}", path.display()));
        }
    }

    fn print(&mut self, w: WindowId, file: &str) -> Result {
        let view = self.current(w).ok_or("there is no page")?;
        if file.is_empty() && self.set("print.command").is_empty() {
            self.open_prompt(w, "", None, &format!("print {}/page.pdf", self.set("download.directory")));
            return Ok(());
        }
        let path = if file.is_empty() { self.paths.runtime.join(format!("print-{}.pdf", crate::random_hex())) } else { config::resolve(file, None) };
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        self.ask_replace(w, path, move |app, path| {
            if let Some(path) = path
                && app.tabs.contains_key(&view)
            {
                app.backend.print(view, &path.display().to_string());
            }
        });
        Ok(())
    }

    /// Gives a file that was made for it to the printer.
    pub fn printed(&mut self, path: &str, done: bool) {
        if !done {
            return self.error(format!("{path} could not be written"));
        }
        if !Path::new(path).starts_with(&self.paths.runtime) {
            return self.message(format!("printed to {path}"));
        }
        let command = self.set("print.command").to_string();
        let path = path.to_string();
        let words = language::words(&command).unwrap_or_default().iter().map(|w| w.expand(&|v| (v == "file").then(|| path.clone()))).collect();
        self.run_program(Program { words, ..Program::default() }, move |app, result| {
            let _ = fs::remove_file(&path);
            match result {
                Ok(_) => app.message("printed"),
                Err(e) => app.error(format!("print.command: {e}")),
            }
        });
    }

    fn zoom(&mut self, w: WindowId, call: &Ready) -> Result {
        let view = self.current(w).ok_or("there is no page")?;
        let now = self.tabs[&view].zoom;
        let site = self.guard.plan(&self.tabs[&view].url).zoom;
        // That of all sites.
        let usual = self.guard.plan("").zoom;
        let zoom = match call.argument(0) {
            None => call.count.unwrap_or(usual),
            Some("reset") => usual,
            Some("in") => ZOOM.iter().copied().find(|z| *z > now).unwrap_or(300),
            Some("out") => ZOOM.iter().rev().copied().find(|z| *z < now).unwrap_or(30),
            Some(n) => n.trim_end_matches('%').parse().map_err(|_| format!("\"{n}\" is not in, out, reset or a number"))?,
        };
        if !(30..=300).contains(&zoom) {
            return Err("the size must be from 30 to 300".into());
        }
        self.tabs.get_mut(&view).expect("current").zoom = zoom;
        self.backend.zoom(view, zoom);
        if call.is("keep") && zoom != site {
            let host = host::site(guard::host(&self.url(w)?)).to_string();
            if !host.is_empty() {
                let value = if zoom == usual { serde_json::Value::Null } else { zoom.to_string().into() };
                self.guard.engine.apply(&[Change::new("switch", format!("zoom: {host}"), value)])?;
                self.changed_by_user();
            }
        }
        Ok(())
    }

    // ---- Tabs ----

    fn step(&mut self, w: WindowId, by: i64) -> Result {
        let window = self.window(w)?;
        let n = window.tabs.len() as i64;
        let at = window.tabs.iter().position(|t| *t == window.current).unwrap_or(0) as i64;
        if let Some(view) = window.tabs.get((at + by).rem_euclid(n.max(1)) as usize).copied() {
            self.select(view);
        }
        Ok(())
    }

    fn tab_select(&mut self, w: WindowId, text: &str, count: Option<u32>) -> Result {
        let window = self.window(w)?;
        let tabs = &window.tabs;
        let number = if text.is_empty() { count.map(i64::from) } else { text.parse().ok() };
        let view = match (number, text) {
            (Some(n), _) if n > 0 => tabs.get(n as usize - 1).copied(),
            (Some(n), _) => usize::try_from(tabs.len() as i64 + n).ok().and_then(|i| tabs.get(i)).copied(),
            (None, "") => return Err("which tab?".into()),
            (None, "last") => tabs.iter().copied().filter(|t| *t != window.current).max_by_key(|t| self.tabs.get(t).map_or(0, |t| t.used)),
            (None, words) => {
                let words = words.to_lowercase();
                tabs.iter().copied().find(|t| {
                    self.tabs.get(t).is_some_and(|t| {
                        let text = format!("{}\n{}", t.title, t.address()).to_lowercase();
                        words.split_whitespace().all(|w| text.contains(w))
                    })
                })
            }
        };
        self.select(view.ok_or("there is no such tab")?);
        Ok(())
    }

    fn tab_move(&mut self, w: WindowId, call: &Ready) -> Result {
        let view = self.current(w).ok_or("there is no page")?;
        let to = call.argument(0).map(str::to_string).or(call.count.map(|c| c.to_string())).ok_or("where to?")?;
        let number: i64 = to.parse().map_err(|_| format!("\"{to}\" is not a position"))?;
        let tabs = &mut self.window_mut(w)?.tabs;
        let at = tabs.iter().position(|t| *t == view).ok_or("there is no page")? as i64;
        let n = tabs.len() as i64;
        let new = if to.starts_with(['+', '-']) { (at + number).rem_euclid(n) } else { (number - 1).clamp(0, n - 1) };
        tabs.remove(at as usize);
        tabs.insert(new as usize, view);
        Ok(())
    }

    /// Moves a tab to another window.
    fn move_tab(&mut self, view: ViewId, to: WindowId) {
        let Some(from) = self.tabs.get(&view).map(|t| t.window) else { return };
        self.stop_hints(from);
        let next = {
            let Some(w) = self.windows.get_mut(&from) else { return };
            w.tabs.retain(|t| *t != view);
            w.tabs.iter().copied().max_by_key(|t| self.tabs.get(t).map_or(0, |t| t.used))
        };
        self.backend.move_view(view, to);
        self.tabs.get_mut(&view).expect("checked").window = to;
        self.windows.get_mut(&to).expect("just opened").tabs.push(view);
        if let Some(next) = next {
            self.select(next);
        }
        self.select(view);
    }

    fn escape(&mut self, w: WindowId) {
        let Some(window) = self.windows.get_mut(&w) else { return };
        window.message = None;
        if window.prompt.is_some() {
            return self.close_prompt(w);
        }
        if self.active_ask(w).is_some() {
            return self.answer(w, None);
        }
        let Some(window) = self.windows.get_mut(&w) else { return };
        if window.hints.is_some() {
            return self.stop_hints(w);
        }
        if window.mode != Mode::Normal {
            return self.set_mode(w, Mode::Normal);
        }
        if std::mem::take(&mut window.interrupted) && self.visible_ask(w).is_some() {
            return;
        }
        let Some(window) = self.windows.get_mut(&w) else { return };
        window.notice = None;
        if std::mem::take(&mut window.fullscreen) {
            self.backend.fullscreen(w, false);
        }
        if let Some(view) = self.current(w)
            && let Some(tab) = self.tabs.get_mut(&view)
            && tab.found.take().is_some()
        {
            self.backend.find(view, "", false, false);
        }
    }

    fn yank(&mut self, w: WindowId, what: &str, primary: bool) -> Result {
        let tab = self.tab(w).ok_or("there is no page")?;
        let (url, title) = (tab.address().to_string(), tab.name().to_string());
        let text = match what {
            "" | "url" => url,
            "title" => title,
            "host" => host::of_url(&url).unwrap_or("").into(),
            "link" => tab.hover.clone(),
            "markdown" => format!("[{}]({url})", title.replace(['[', ']'], "")),
            "selection" => {
                self.with_selection(w, move |app, text| app.yanked(text, primary));
                return Ok(());
            }
            other => other.into(),
        };
        self.yanked(text, primary);
        Ok(())
    }

    fn yanked(&mut self, text: String, primary: bool) {
        if text.is_empty() {
            return self.message("There is nothing to copy.");
        }
        self.backend.set_clipboard(primary, &text);
        let short: String = text.chars().take(200).collect();
        self.message(format!("copied {short}"));
    }

    // ---- Sites ----

    fn change_site(&mut self, changes: &[Change], keep: bool) -> Result {
        let engine = &self.guard.engine;
        if keep { engine.apply(changes)? } else { engine.apply_temporarily(changes)? }
        if keep {
            self.changed_by_user();
        }
        Ok(())
    }

    fn site(&mut self, w: WindowId, call: &Ready) -> Result {
        let url = self.url(w)?;
        let exact = guard::host(&url).to_string();
        let scope = match (call.is("everywhere"), call.is("host")) {
            (true, _) => "*".to_string(),
            (_, true) => exact.clone(),
            _ => host::site(&exact).to_string(),
        };
        if scope.is_empty() {
            return Err("this page does not belong to a site".into());
        }
        // `javascript off` says the same as `no-scripting true`, and is easier to understand.
        let typed = call.argument(0).unwrap_or("");
        let opposite = format!("no-{}", if typed == "javascript" { "scripting" } else { typed });
        let (name, is_opposite) = if switches::definition(typed).is_some() { (typed.to_string(), false) } else { (opposite, true) };
        let d = switches::definition(&name).ok_or_else(|| format!("unknown switch \"{typed}\". browser:site lists all of them"))?;
        let now = self.guard.engine.store().switch(d.name, &exact).value.to_string();
        let value = call.argument(1).unwrap_or("toggle");
        let value = match (value, d.kind) {
            ("default", _) => None,
            ("toggle", switches::Kind::Bool) => Some(if now == "true" { "false" } else { "true" }.to_string()),
            ("toggle", switches::Kind::OneOf(all)) => {
                // Between the strict and the convenient choice.
                let (a, b) = match d.name {
                    "cookies" | "storage" => ("session", "allow"),
                    "dark" => ("off", if now == "force" { "force" } else { "css" }),
                    _ => ("block", "allow"),
                };
                debug_assert!(all.contains(&a) && all.contains(&b));
                Some(if now == b { a } else { b }.to_string())
            }
            ("toggle", _) => return Err(format!("{typed} needs a value")),
            ("on" | "true" | "yes", switches::Kind::Bool) => Some((!is_opposite).to_string()),
            ("off" | "false" | "no", switches::Kind::Bool) => Some(is_opposite.to_string()),
            (v, _) => Some(v.to_string()),
        };
        let change = Change::new("switch", format!("{}: {scope}", d.name), value.clone().map_or(serde_json::Value::Null, Into::into));
        self.change_site(&[change], call.is("keep"))?;
        let value = value.unwrap_or_else(|| self.guard.engine.store().switch(d.name, &exact).value.to_string());
        self.message(format!("{}: {scope} {value}{}", d.name, if call.is("keep") { "" } else { " (until the browser ends)" }));
        match d.name {
            "zoom" => {
                let zoom = self.guard.plan(&url).zoom;
                if let Some(view) = self.current(w) {
                    self.tabs.get_mut(&view).expect("current").zoom = zoom;
                    self.backend.zoom(view, zoom);
                }
            }
            // These take effect at the next question, or when the site is closed.
            "camera" | "microphone" | "location" | "protected-media" | "container" | "desktop-site" => {}
            // Only the engine has to begin anew.
            "dark" if now != "force" && value != "force" => self.darken(),
            _ => self.reload(w),
        }
        Ok(())
    }

    fn reload(&mut self, w: WindowId) {
        if let Some(view) = self.current(w) {
            match self.tabs[&view].failed.clone() {
                Some((url, _)) => self.load(view, &url),
                None => self.backend.reload(view, false),
            }
        }
    }

    fn rule(&mut self, rule: &str, keep: bool) -> Result {
        let words: Vec<&str> = rule.split_whitespace().collect();
        let (key, action) = match words[..] {
            [source, destination, kind, action] => (format!("{source} {destination} {kind}"), action),
            _ => return Err("a rule has four parts: source destination type action".into()),
        };
        let value = if matches!(action, "remove" | "default") { serde_json::Value::Null } else { action.into() };
        let collection = if words[1].contains("://") { "url-rule" } else { "rule" };
        self.change_site(&[Change::new(collection, key, value)], keep)?;
        self.message(format!("{rule}{}", if keep { "" } else { " (until the browser ends)" }));
        Ok(())
    }

    fn trust(&mut self, w: WindowId, keep: bool) -> Result {
        let url = self.url(w)?;
        let site = guard::site(&url);
        if site.is_empty() {
            return Err("this page does not belong to a site".into());
        }
        let change = match self.guard.plan(&url).trusted {
            Some(directive) => Change::new("trusted", directive, serde_json::Value::Null),
            None => Change::new("trusted", site.as_str(), true),
        };
        let on = change.value.is_null();
        self.change_site(&[change], keep)?;
        self.message(format!("filtering is {} for {site}{}", if on { "on" } else { "off" }, if keep { "" } else { " (until the browser ends)" }));
        self.reload(w);
        Ok(())
    }

    fn import(&mut self, file: &str, replace: bool) -> Result {
        let path = config::resolve(file, None);
        let text = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let text = String::from_utf8_lossy(&text);
        if text.trim_start_matches('\u{feff}').trim_start().starts_with('<') {
            let result = self.guard.engine.import_bookmarks(&text)?;
            self.message(format!("{} bookmarks added, {} left out", result.added, result.skipped));
        } else {
            self.guard.engine.import(&text, replace, false).map_err(|e| e.to_string())?;
            self.message(format!("imported {}", path.display()));
            self.update_lists(Update::default());
        }
        self.changed_by_user();
        Ok(())
    }

    fn bookmark_add(&mut self, w: WindowId, call: &Ready) -> Result {
        let url = match call.option("url") {
            Some(url) => self.address(url)?,
            None => self.url(w)?,
        };
        let title = match call.rest.as_str() {
            "" if call.option("url").is_none() => self.tab(w).map_or(String::new(), |t| t.title.clone()),
            title => title.into(),
        };
        // Folders are made if they do not exist.
        let mut parent: Option<String> = None;
        for name in browser_core::bookmark_text::parse_path(call.option("folder").unwrap_or("")) {
            let found = bookmarks::list(&self.guard.engine.store()).into_iter().find(|b| b.url.is_none() && b.parent == parent && b.title == name);
            parent = match found {
                Some(b) => Some(b.id),
                None => self.guard.engine.edit_bookmarks(&bookmarks::Edit::Add { title: name, url: None, parent, before: None })?,
            };
        }
        if bookmarks::list(&self.guard.engine.store()).iter().any(|b| b.url.as_ref() == Some(&url) && b.parent == parent) {
            return Err(format!("{url} is already there"));
        }
        self.guard.engine.edit_bookmarks(&bookmarks::Edit::Add { title: title.clone(), url: Some(url.clone()), parent, before: None })?;
        self.changed_by_user();
        self.message(format!("added {} to the bookmarks", if title.is_empty() { &url } else { &title }));
        Ok(())
    }

    // ---- Configuration ----

    fn configure(&mut self, call: &Ready) -> Result {
        let name = call.argument(0).unwrap_or("");
        if call.name != "set" || !call.is("output") || settings::find(name).is_none() || settings::is_late(name) {
            return self.change(call, |c| c.apply(call).unwrap_or(Ok(())));
        }
        // At the start, everything waits for such programs, but not now.
        let (call, name) = (call.clone(), name.to_string());
        self.run_program(Program::from_text(&call.rest)?, move |app, result| {
            let text = result.map(|t| String::from_utf8_lossy(&t).into_owned());
            if let Err(e) = text.and_then(|t| app.change(&call, |c| c.settings.set_from(&name, &call.rest, &t))) {
                app.error(format!("set: {e}"));
            }
        });
        Ok(())
    }

    fn change(&mut self, call: &Ready, how: impl FnOnce(&mut Config) -> Result) -> Result {
        let old = self.config.clone();
        if call.name == "bar" {
            // Typed by hand, it adds to what is there.
            if call.is("none") {
                self.config.restart_bars();
            }
        }
        how(&mut self.config)?;
        self.configured(Some(&old));
        let changed = matches!(call.name, "toggle" | "cycle").then(|| {
            let name = call.argument(0).unwrap_or("");
            (name.to_string(), self.config.settings.get(name).to_string())
        });
        if call.is("save") {
            match &changed {
                // At the next start, it would be a change of something else.
                Some((name, value)) => {
                    for call in language::parse(&format!("set {name} {}", language::quote(value)), &Default::default())? {
                        config::save(&self.paths.config, &call.expand(&|_| None, None, &Default::default()))?;
                    }
                }
                None => config::save(&self.paths.config, call)?,
            }
            self.config_seen();
        }
        if let Some((name, value)) = changed {
            self.message(format!("{name} = {value}"));
        }
        Ok(())
    }

    /// Reads the file again. What was only changed for now is forgotten.
    pub fn reload_config(&mut self) {
        self.config_seen();
        let path = self.paths.config.clone();
        let (new, mistakes) = Config::load(&path, false);
        self.reloads += 1;
        if !new.is_incomplete {
            return self.reloaded(new, mistakes);
        }
        // Programs can take their time.
        let number = self.reloads;
        self.meanwhile(
            move || Config::load(&path, true),
            move |app, (new, mistakes)| {
                if app.reloads == number {
                    app.reloaded(new, mistakes);
                }
            },
        );
    }

    fn reloaded(&mut self, new: Config, mistakes: Vec<config::Mistake>) {
        let old = std::mem::replace(&mut self.config, new);
        self.configured(Some(&old));
        self.report(&mistakes);
        self.mistakes = mistakes;
    }

    pub fn report(&mut self, mistakes: &[config::Mistake]) {
        if !mistakes.is_empty() {
            self.error(mistakes.iter().map(|m| m.to_string()).collect::<Vec<_>>().join("\n"));
        }
    }

    // ---- Other programs ----

    /// Does something in another thread, and then something with the result in this one.
    fn meanwhile<T: Send + 'static>(&mut self, job: impl FnOnce() -> T + Send + 'static, then: impl FnOnce(&mut App, T) + 'static) {
        let id = self.number();
        // What follows stays on this thread.
        self.replies.insert(id, Box::new(|_, _| {}));
        let (to, from) = std::sync::mpsc::channel();
        self.timers.insert(
            id,
            Box::new(move |app| {
                if let Ok(result) = from.recv() {
                    then(app, result);
                }
            }),
        );
        self.work(move || {
            let _ = to.send(job());
            Box::new(move |app| {
                app.replies.remove(&id);
                if let Some(then) = app.timers.remove(&id) {
                    then(app);
                }
            })
        });
    }

    pub fn run_program(&mut self, program: Program, then: impl FnOnce(&mut App, std::result::Result<Vec<u8>, String>) + 'static) {
        self.meanwhile(move || program.run(), then);
    }

    /// Runs a program, and then what it has written as commands.
    fn run_lines(&mut self, w: WindowId, program: Program) {
        self.run_program(program, move |app, result| match result {
            Err(e) => app.error(e),
            Ok(text) => {
                for line in String::from_utf8_lossy(&text).lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
                    app.run(w, line, None);
                }
            }
        });
    }

    /// The settings, with the values of those that wait for a program until they are needed.
    pub fn with_late(&mut self, names: &[&'static str], then: impl FnOnce(&mut App, std::result::Result<Settings, String>) + 'static) {
        let mut settings = self.config.settings.clone();
        let programs: Vec<(&'static str, String)> = names.iter().filter_map(|n| Some((*n, settings.awaits(n)?.to_string()))).collect();
        if programs.is_empty() {
            return then(self, Ok(settings));
        }
        let job = move || {
            // One after the other, as they may ask the user for something.
            for (name, program) in programs {
                let output = Program::from_text(&program).and_then(|p| p.run());
                output.and_then(|t| settings.set_from(name, &program, &String::from_utf8_lossy(&t))).map_err(|e| format!("{name}: {e}"))?;
            }
            Ok(settings)
        };
        self.meanwhile(job, then);
    }

    /// Runs a command from the configuration, where `{name}` stands for values.
    pub fn spawn_with(&mut self, view: ViewId, command: &str, values: &[(&str, String)], environment: Vec<(String, String)>, input: Vec<u8>, then: impl FnOnce(&mut App, std::result::Result<Vec<u8>, String>) + 'static) {
        let _ = view;
        match program(command, &|n| values.iter().find(|(name, _)| *name == n).map(|(_, v)| v.clone())) {
            Ok(words) => self.run_program(Program { words, environment, input }, then),
            Err(e) => then(self, Err(e)),
        }
    }

    pub fn spawn(&mut self, view: ViewId, command: &str, environment: Vec<(String, String)>, input: Vec<u8>, then: impl FnOnce(&mut App, std::result::Result<Vec<u8>, String>) + 'static) {
        self.spawn_with(view, command, &[], environment, input, then);
    }

    fn spawn_command(&mut self, w: WindowId, call: &Ready, values: &[(&str, String)]) -> Result {
        let value = |name: &str| values.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone()).or_else(|| self.value(w, name, call.count));
        let words = if call.is("shell") {
            vec!["sh".into(), "-c".into(), call.rest.clone()]
        } else {
            program(&call.rest, &value)?
        };
        let environment = VARIABLES.iter().filter_map(|n| Some((format!("BROWSER_{}", n.to_uppercase()), value(n)?))).collect();
        let show = call.is("message");
        let program = Program { words, environment, input: Vec::new() };
        if call.is("commands") {
            self.run_lines(w, program);
            return Ok(());
        }
        self.run_program(program, move |app, result| match result {
            Err(e) => app.error(e),
            Ok(text) if show => app.message(String::from_utf8_lossy(&text).trim_end()),
            Ok(_) => {}
        });
        Ok(())
    }

    /// A link for another program.
    pub fn external(&mut self, view: ViewId, url: &str) {
        let scheme = url.split(':').next().unwrap_or("").to_string();
        let Some(command) = self.config.settings.family("handler.").remove(&scheme) else {
            return self.message(format!("{url}\nNo program is set for such links: set handler.{scheme} …"));
        };
        let url = url.to_string();
        let who = guard::origin(&self.guard.shown(view)).unwrap_or_default();
        let text = format!("Open {url} with {}?", command.split(' ').next().unwrap_or(""));
        self.ask(Ok(view), &who, &text, super::line::choice(&[('y', "yes", ""), ('n', "no", "no")]), "", move |app, answer| {
            if answer.is_none_or(|a| a == "no") {
                return;
            }
            // Without a place for it, it is the last argument.
            let command = if command.contains("{url}") { command } else { format!("{command} {{url}}") };
            app.spawn_with(view, &command, &[("url", url)], Vec::new(), Vec::new(), |app, result| {
                if let Err(e) = result {
                    app.error(e);
                }
            });
        });
    }
}

/// What was typed, if it is an address and not words to search for. `pattern` decides if there is no scheme.
fn as_address(typed: &str, pattern: &str) -> Option<String> {
    if typed.starts_with('/') || typed.starts_with("~/") {
        let path = config::resolve(typed, None);
        return path.exists().then(|| format!("file://{}", encode_path(&path.display().to_string())));
    }
    if let Some((scheme, after)) = typed.split_once(':') {
        let scheme = scheme.to_ascii_lowercase();
        let valid = scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        let has_host = after.strip_prefix("//").is_some_and(|a| {
            let host = a.split(['/', '?', '#']).next().unwrap_or("");
            !matches!(scheme.as_str(), "http" | "https") || !host.is_empty() && !host.contains(char::is_whitespace)
        });
        let known = ["about", "blob", "browser", "data", "view-source", "mailto", "tel", "magnet", "devtools"].contains(&scheme.as_str());
        if valid && (has_host || scheme == "javascript" || known && !after.is_empty() && !after.starts_with(char::is_whitespace)) {
            return Some(typed.into());
        }
    }
    if !settings::pattern(pattern).is_ok_and(|p| p.is_match(typed)) {
        return None;
    }
    let name = typed.split(['/', '?', '#', ':']).next().unwrap_or("").to_ascii_lowercase();
    // Nobody can have a certificate for it.
    let is_here = name == "localhost" || name.ends_with(".localhost");
    Some(format!("{}://{typed}", if is_here { "http" } else { "https" }))
}

fn encode(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
    text.bytes().map(|b| if plain(b) { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") }).collect()
}

fn encode_path(text: &str) -> String {
    text.split('/').map(|p| encode(p).replace('+', "%20")).collect::<Vec<_>>().join("/")
}

pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes.get(i + 1..i + 3).filter(|_| bytes[i] == b'%').and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The address of what contains this page.
fn up(url: &str, times: u32) -> Option<String> {
    let (scheme, host, after) = crate::bars::parts(url);
    let mut path = after;
    for i in 0..times {
        // First what follows the path, if anything.
        if let Some(end) = path.find(['?', '#']).filter(|e| *e > 0) {
            path = &path[..end];
            continue;
        }
        let trimmed = path.trim_end_matches('/');
        if trimmed.is_empty() || path.starts_with(['?', '#']) {
            if i == 0 && path.len() <= 1 {
                return None;
            }
            path = "";
            break;
        }
        path = &trimmed[..=trimmed.rfind('/')?];
    }
    Some(format!("{scheme}{host}{}", if path.is_empty() { "/" } else { path }))
}

/// Adds to the last number behind the host.
fn increment(url: &str, by: i64) -> Option<String> {
    let after = crate::bars::parts(url).2;
    let start = url.len() - after.len();
    let end = after.rfind(|c: char| c.is_ascii_digit())? + 1;
    // Digits after a percent sign are a letter.
    let from = after[..end].rfind(|c: char| !c.is_ascii_digit()).map_or(0, |i| i + 1);
    let digits = &after[from..end];
    let n = digits.parse::<i64>().ok()?.checked_add(by)?.max(0);
    Some(format!("{}{n:0width$}{}", &url[..start + from], &after[end..], width = digits.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed() {
        let usual = settings::find("open.address").unwrap().default;
        for (typed, url) in [
            ("example.org", "https://example.org"),
            ("Example.ORG.", "https://Example.ORG."),
            ("example.org/a?b", "https://example.org/a?b"),
            ("example.org?a=b.c d".split(' ').next().unwrap(), "https://example.org?a=b.c"),
            ("my_nas.a-b.xn--p1ai/ä", "https://my_nas.a-b.xn--p1ai/ä"),
            ("http://a.example/", "http://a.example/"),
            ("HTTP://a.example/a b", "HTTP://a.example/a b"),
            ("ftp://a b", "ftp://a b"),
            ("localhost", "http://localhost"),
            ("localhost:8000/x", "http://localhost:8000/x"),
            ("a.localhost:8000#x", "http://a.localhost:8000#x"),
            ("127.0.0.1", "https://127.0.0.1"),
            ("127.0.0.1:80/x", "https://127.0.0.1:80/x"),
            ("[::1]:80", "https://[::1]:80"),
            ("[FE80::1]/x", "https://[FE80::1]/x"),
            ("nas:5000", "https://nas:5000"),
            ("nas/", "https://nas/"),
            ("browser:help", "browser:help"),
            ("about:blank", "about:blank"),
            ("javascript: 1", "javascript: 1"),
            ("bücher.example", "https://bücher.example"),
        ] {
            assert_eq!(as_address(typed, usual).as_deref(), Some(url), "{typed}");
        }
        for typed in ["", "two words", "word", "1.5", "what: why", "about: why", "a..b", "what?", "C++", "/nonexistent/x", "std::fs", "example.org and more", "http://two words/", "https://", "and/or", "me@example.org", "x:y", "1:2:3", "example.org:x", "\u{1}.org"] {
            assert_eq!(as_address(typed, usual), None, "{typed}");
        }
        assert_eq!(as_address("/", usual).as_deref(), Some("file:///"));
        // The whole text has to match.
        for (pattern, typed, is_address) in [(r"\w+\.org|nas", "nas", true), (r"\w+\.org|nas", "nas1", false), (r"\w+\.org|nas", "x.org.example", false), ("", "x", false), (r"\S+", "word", true)] {
            assert_eq!(as_address(typed, pattern).is_some(), is_address, "{pattern} {typed}");
        }
        assert!(as_address("http://x/", "").is_some());
        assert_eq!(encode("ä &x"), "%C3%A4+%26x");
        assert_eq!(percent_decode("a%20b%zz%"), "a b%zz%");
    }

    #[test]
    fn going_up() {
        let all = |url, n| up(url, n).unwrap_or_default();
        assert_eq!(all("https://a.example/b/c/d?e#f", 1), "https://a.example/b/c/d");
        assert_eq!(all("https://a.example/b/c/d", 1), "https://a.example/b/c/");
        assert_eq!(all("https://a.example/b/c/", 1), "https://a.example/b/");
        assert_eq!(all("https://a.example/b/c/", 9), "https://a.example/");
        assert_eq!(all("https://a.example/?x", 1), "https://a.example/");
        assert_eq!(up("https://a.example/", 1), None);
    }

    #[test]
    fn counting() {
        assert_eq!(increment("https://a1.example/p09/x", 1).as_deref(), Some("https://a1.example/p10/x"));
        assert_eq!(increment("https://a.example/?page=3#x", -5).as_deref(), Some("https://a.example/?page=0#x"));
        assert_eq!(increment("https://a1.example/", 1), None);
    }
}
