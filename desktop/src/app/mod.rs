//! The browser: windows, tabs, and what happens with them.
//!
//! [`Shell`] stands between the backend and [`App`]. What the backend reports while the browser is
//! just doing something waits until that is finished.

pub mod data;
mod line;
mod page;
mod run;
mod show;
mod sync;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub use self::{run::VARIABLES, show::help};

use crate::backend::{self, Backend, Colour, DownloadState, Drawing, EngineSetting, Event, Failure, Going, Handler, Kind, Profile, Script, Target, ViewEvent, ViewId, WindowId, World};
use crate::bars::Hit;
use crate::config::{Config, Mistake};
use crate::remote::{Answer, Request};
use crate::guard::{self, Guard, Step, is_web};
use crate::keys::{self, Key, Mode, Name, Outcome, Typed};
use crate::settings;
use line::{Ask, Prompt};
use page::{Filling, Hints};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub type Then = Box<dyn FnOnce(&mut App)>;
type Done = Box<dyn FnOnce(&mut App) + Send>;
type Gathered = Box<dyn FnOnce(&mut App, Vec<Option<String>>)>;
type Replied = Box<dyn FnOnce(&mut App, Option<String>)>;

const WHITE: Colour = 0xffff_ffff;

/// Where everything is kept.
#[derive(Clone, Debug, Default)]
pub struct Paths {
    /// The configuration file. Bookmarks, rules and filters are next to it.
    pub config: PathBuf,
    pub data: PathBuf,
    /// For files that only matter while the browser runs.
    pub runtime: PathBuf,
}

#[derive(Default)]
pub struct Tab {
    window: WindowId,
    private: bool,
    url: String,
    title: String,
    loading: bool,
    /// Whether a page is about to be shown, as opposed to another address of the same one.
    is_fresh: bool,
    progress: i32,
    /// An address that could not be loaded, and why.
    failed: Option<(String, String)>,
    /// The address without encryption that was replaced by one with it.
    /// To be loaded when the tab is shown for the first time.
    later: Option<String>,
    scroll: Option<i32>,
    hover: String,
    audible: bool,
    muted: bool,
    found: Option<(i32, i32)>,
    searched: Option<(String, bool)>,
    zoom: u32,
    /// Behind the page, and before there is one.
    background: Colour,
    /// When it was shown last, as a number that only grows.
    used: u64,
    opener: Option<ViewId>,
    /// Sites shown since the tab was opened. What they have stored is needed to go back.
    sites: BTreeSet<String>,
    asks: VecDeque<Ask>,
    /// The entry of the password manager that was filled last, and the page.
    filled: Option<(String, String)>,
}

impl Tab {
    /// What the user thinks is open there.
    pub fn address(&self) -> &str {
        match (&self.failed, &self.later) {
            (Some((url, _)), _) | (None, Some(url)) => url,
            _ => &self.url,
        }
    }

    fn name(&self) -> &str {
        if self.title.is_empty() { self.address() } else { &self.title }
    }
}

struct Message {
    text: String,
    is_error: bool,
    id: u64,
}

/// A place above the bars that can be clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    Proposal(usize),
    Choice(char),
    /// Leaves the page, to answer a question.
    Answer,
}

#[derive(Default)]
pub struct Window {
    private: bool,
    tabs: Vec<ViewId>,
    current: ViewId,
    mode: Mode,
    /// Insert mode or hints have ended without a key for that. Whoever is typing may not have
    /// noticed yet, so that no key is an answer to the page before Escape.
    interrupted: bool,
    typed: Typed,
    /// Counts key presses, to know whether a timer is still about the same.
    presses: u64,
    /// What keys were for when the last one was pressed: the mode, and whether there was a question.
    pressed_for: Option<(Mode, bool)>,
    prompt: Option<Prompt>,
    asks: VecDeque<Ask>,
    /// The question that can be answered now.
    shown: Option<u64>,
    message: Option<Message>,
    /// Which page fills the screen, as it could then show anything. Apart from messages, which pages
    /// can cause.
    notice: Option<(String, u64)>,
    hints: Option<Hints>,
    fullscreen: bool,
    width: i32,
    hits: BTreeMap<(u8, i32), Vec<Hit>>,
    over: Vec<show::Place>,
    drawn: HashMap<u8, Drawing>,
    title: String,
    input: Option<backend::Input>,
}

struct Download {
    id: u64,
    name: String,
    path: PathBuf,
    size: Option<u64>,
    received: u64,
    state: DownloadState,
}

/// Results of scripts in several frames.
struct Gather {
    left: usize,
    results: Vec<Option<String>>,
    then: Gathered,
}

pub struct App {
    backend: Rc<dyn Backend>,
    pub guard: Arc<Guard>,
    paths: Paths,
    config: Config,
    mistakes: Vec<Mistake>,
    tabs: BTreeMap<ViewId, Tab>,
    windows: BTreeMap<WindowId, Window>,
    /// The window used last.
    active: WindowId,
    /// Commands from a bar are about the tab that was clicked.
    target: Option<ViewId>,
    /// For windows and views. Numbers are never used twice.
    last_id: u32,
    last_number: u64,
    line_height: i32,
    replies: HashMap<u64, Replied>,
    gathers: HashMap<u64, Gather>,
    /// How often the configuration was read again.
    reloads: u64,
    timers: HashMap<u64, Then>,
    clearing: HashMap<u64, (BTreeSet<String>, bool)>,
    /// As long as cookies from earlier sessions are loaded.
    old_cookies: Option<u64>,
    work: (mpsc::Sender<Done>, mpsc::Receiver<Done>),
    downloads: Vec<Download>,
    closed: Vec<(String, String)>,
    visited: Vec<(u64, String, String)>,
    /// Lines typed in the prompt.
    lines: Vec<String>,
    last_command: Option<(String, Option<u32>)>,
    /// Whether what happens now is because of a key that is still down.
    held: bool,
    /// The keys that commands are typing right now.
    typing: Vec<String>,
    filling: Option<Filling>,
    messages: VecDeque<(u64, String)>,
    /// What a caller from outside gets to read.
    output: Option<Answer>,
    sync: sync::State,
    files: data::Files,
    quitting: bool,
    /// What to do once everything is ready.
    start: Option<Vec<Then>>,
    /// Whether the filters are still being prepared.
    is_compiling: bool,
}

/// Reaches the browser from any thread.
#[derive(Clone)]
pub struct Remote {
    to: mpsc::Sender<Done>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Remote {
    pub fn run(&self, job: impl FnOnce(&mut App) + Send + 'static) {
        if self.to.send(Box::new(job)).is_ok() {
            (self.wake)();
        }
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl App {
    pub fn new(backend: Rc<dyn Backend>, guard: Arc<Guard>, paths: Paths, config: Config) -> Self {
        let mut app = Self {
            files: data::Files::new(&paths),
            sync: sync::State::load(&paths),
            backend,
            guard,
            paths,
            config,
            mistakes: Vec::new(),
            tabs: BTreeMap::new(),
            windows: BTreeMap::new(),
            active: 0,
            target: None,
            last_id: 0,
            last_number: 0,
            line_height: 1,
            replies: HashMap::new(),
            gathers: HashMap::new(),
            reloads: 0,
            timers: HashMap::new(),
            clearing: HashMap::new(),
            old_cookies: None,
            work: mpsc::channel(),
            downloads: Vec::new(),
            closed: Vec::new(),
            visited: Vec::new(),
            lines: Vec::new(),
            last_command: None,
            held: false,
            typing: Vec::new(),
            filling: None,
            messages: VecDeque::new(),
            output: None,
            quitting: false,
            start: None,
            is_compiling: false,
        };
        app.configured(None);
        app
    }

    // ---- Beginning ----

    /// Prepares everything, and then opens the first page.
    pub fn start(&mut self, request: Request, mistakes: Vec<Mistake>) {
        self.start = Some(Vec::new());
        self.load_history();
        self.read_files();
        self.watch_files();
        if self.guard.engine.needs_compiling() {
            self.is_compiling = true;
            self.compile(|app| {
                app.is_compiling = false;
                app.begin();
            });
        }
        // What a crash has left behind, as nothing is open yet.
        self.forget_closed_sites();
        self.load_old_cookies();
        self.when_ready(move |app| {
            let commands = request.arguments.iter().all(|a| a.starts_with(':'));
            if !app.restore_session() && commands {
                app.open_start_page();
            }
            app.serve(request, |_, _| {});
            app.report(&mistakes);
            app.mistakes = mistakes;
            for notice in app.guard.engine.take_notices() {
                app.error(notice);
            }
            app.check_age();
            app.update_regularly();
        });
        // A page that waits for ever would be worse.
        self.after(Duration::from_secs(5), App::begin_now);
        self.begin();
    }

    /// Does something as soon as the first window is there.
    pub fn when_ready(&mut self, then: impl FnOnce(&mut App) + 'static) {
        match &mut self.start {
            Some(waiting) => waiting.push(Box::new(then)),
            None => then(self),
        }
    }

    fn begin(&mut self) {
        if self.clearing.is_empty() && self.old_cookies.is_none() && !self.is_compiling {
            self.begin_now();
        }
    }

    fn begin_now(&mut self) {
        for then in self.start.take().unwrap_or_default() {
            then(self);
        }
    }

    /// Does what was given on a command line.
    pub fn serve(&mut self, request: Request, then: impl FnOnce(&mut App, Answer) + 'static) {
        // The selection is fetched before, as the answer contains what is known at once.
        if request.arguments.iter().any(|a| a.starts_with(':') && run::needs_selection(a, &self.config.aliases, 0)) {
            self.with_selection(self.active, move |app, text| {
                let answer = app.served(&request, &[("selection", text)]);
                then(app, answer);
            });
        } else {
            let answer = self.served(&request, &[]);
            then(self, answer);
        }
    }

    fn served(&mut self, request: &Request, values: &[(&str, String)]) -> Answer {
        self.output = Some(Answer::default());
        for argument in &request.arguments {
            match argument.strip_prefix(':') {
                Some(command) => {
                    if let Err(e) = self.run_with(self.active, command, None, values) {
                        self.error(e);
                    }
                }
                None => {
                    match self.address(argument) {
                        Ok(url) => self.open_from_outside(&url),
                        Err(e) => self.error(e),
                    }
                }
            }
        }
        self.output.take().unwrap_or_default()
    }

    pub fn open_start_page(&mut self) {
        let url = self.start_page();
        let window = self.open_window(false);
        let view = self.open_tab(window, None, false);
        self.load(view, &url);
    }

    pub fn remote(&self) -> Remote {
        Remote { to: self.work.0.clone(), wake: self.backend.waker() }
    }

    /// The system wants the browser to end.
    pub fn end(&mut self) {
        self.quit(false);
    }

    fn id(&mut self) -> u32 {
        self.last_id += 1;
        self.last_id
    }

    fn number(&mut self) -> u64 {
        self.last_number += 1;
        self.last_number
    }

    // ---- Work that takes time ----

    /// Does something on another thread, and then what that returns on this one.
    pub fn work(&self, job: impl FnOnce() -> Done + Send + 'static) {
        let remote = self.remote();
        std::thread::spawn(move || remote.run(job()));
    }

    pub fn after(&mut self, time: Duration, then: impl FnOnce(&mut App) + 'static) {
        let id = self.number();
        self.timers.insert(id, Box::new(then));
        self.backend.timer(id, time);
    }

    /// Runs a script of ours in a frame, and then something with its result, which is JSON.
    fn ask_page(&mut self, view: ViewId, frame: usize, code: &str, then: impl FnOnce(&mut App, Option<String>) + 'static) {
        let id = self.number();
        self.replies.insert(id, Box::new(then));
        self.backend.script(view, frame, World::Own, code, id);
    }

    /// The same in the first `n` frames. Frames that do not answer soon are left out.
    fn ask_frames(&mut self, view: ViewId, n: usize, code: &str, then: impl FnOnce(&mut App, Vec<Option<String>>) + 'static) {
        let id = self.number();
        self.gathers.insert(id, Gather { left: n, results: vec![None; n], then: Box::new(then) });
        for frame in 0..n {
            self.ask_page(view, frame, code, move |app, result| {
                let Some(g) = app.gathers.get_mut(&id) else { return };
                g.results[frame] = result;
                g.left -= 1;
                if g.left == 0 {
                    app.gathered(id);
                }
            });
        }
        self.after(Duration::from_millis(1500), move |app| app.gathered(id));
    }

    fn gathered(&mut self, id: u64) {
        if let Some(g) = self.gathers.remove(&id) {
            (g.then)(self, g.results);
        }
    }

    // ---- Messages ----

    pub fn message(&mut self, text: impl Into<String>) {
        self.say(text.into(), false);
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.say(text.into(), true);
    }

    fn say(&mut self, text: String, is_error: bool) {
        if let Some(output) = &mut self.output {
            output.failed |= is_error;
        }
        if text.is_empty() {
            return;
        }
        if self.messages.len() >= 200 {
            self.messages.pop_front();
        }
        self.messages.push_back((now(), text.clone()));
        if let Some(output) = &mut self.output {
            output.lines.push(if is_error { format!("error: {text}") } else { text.clone() });
        }
        let id = self.number();
        let window = self.active;
        let Some(w) = self.windows.get_mut(&window) else {
            if self.windows.is_empty() {
                eprintln!("{text}");
            }
            return;
        };
        w.message = Some(Message { text, is_error, id });
        let time = self.config.settings.number("message.seconds") * if is_error { 2.0 } else { 1.0 };
        self.after(Duration::from_secs_f64(time), move |app| {
            if let Some(w) = app.windows.get_mut(&window)
                && w.message.as_ref().is_some_and(|m| m.id == id)
            {
                w.message = None;
            }
        });
    }

    // ---- Configuration ----

    fn set(&self, name: &str) -> &str {
        self.config.settings.get(name)
    }

    /// Applies what has changed compared to an older configuration.
    fn configured(&mut self, old: Option<&Config>) {
        let changed = match old {
            Some(old) => old.settings.changed(&self.config.settings),
            None => settings::ALL.iter().map(|d| d.name.to_string()).collect(),
        };
        let s = &self.config.settings;
        for name in &changed {
            match name.strip_prefix("web.") {
                Some("spelling") => self.backend.set(EngineSetting::Spelling(s.get(name))),
                Some(rest) => {
                    if let Some(which) = rest.strip_prefix("font-size.") {
                        self.backend.set(EngineSetting::FontSize(which, s.number(name) as i32));
                    } else if let Some(which) = rest.strip_prefix("font.") {
                        self.backend.set(EngineSetting::Font(which, s.get(name)));
                    } else {
                        self.backend.set(EngineSetting::Attribute(rest, s.is(name)));
                    }
                }
                None if name == "font" => {
                    if let Some((families, size)) = settings::font(s.get(name)) {
                        self.line_height = self.backend.font(families, size);
                    }
                }
                None => {}
            }
        }
        self.guard.configure(s.is("encrypted-first"), s.is("images"));
        if changed.iter().any(|n| n == "history.days") && s.number("history.days") == 0.0 {
            let _ = std::fs::remove_file(self.paths.data.join("history"));
        }
        self.read_dark();
        let later: Vec<&str> = changed.iter().filter(|n| settings::find(n).is_some_and(|d| d.is_for_start())).map(|n| n.as_str()).collect();
        if old.is_some() && !later.is_empty() {
            self.message(format!("At the next start: {}", later.join(", ")));
        }
    }

    fn colour(&self, name: &str) -> Colour {
        self.config.settings.colour(name)
    }

    // ---- Windows and tabs ----

    /// The tab that commands are about.
    fn current(&self, window: WindowId) -> Option<ViewId> {
        self.target.or_else(|| self.windows.get(&window).map(|w| w.current)).filter(|v| self.tabs.contains_key(v))
    }

    fn tab(&self, window: WindowId) -> Option<&Tab> {
        self.current(window).and_then(|v| self.tabs.get(&v))
    }

    fn open_window(&mut self, private: bool) -> WindowId {
        let id = self.id();
        self.backend.open_window(id, self.waiting_colour("") | 0xff00_0000);
        let width = self.backend.width(id);
        self.windows.insert(id, Window { private, width, ..Window::default() });
        self.active = id;
        id
    }

    /// A new tab without a page.
    fn open_tab(&mut self, window: WindowId, opener: Option<ViewId>, in_background: bool) -> ViewId {
        let view = self.id();
        let private = self.windows[&window].private;
        let profile = if private { Profile::Private } else { Profile::Normal };
        // The names of private pages change when the last one was closed, like everything else.
        if !self.tabs.values().any(|t| t.private == private) {
            self.backend.scripts(profile, &self.scripts());
        }
        self.backend.open_view(view, window, profile);
        self.tabs.insert(view, Tab { window, private, opener, zoom: 100, background: WHITE, ..Tab::default() });
        self.set_background(view, self.waiting_colour(""));
        let is_next = self.set("tab.position") == "next";
        let tabs = &self.tabs;
        let w = self.windows.get_mut(&window).expect("it was just used");
        let place = opener.filter(|_| is_next).and_then(|o| w.tabs.iter().position(|t| *t == o)).map(|i| {
            // After the others that were opened from there.
            let related = |v: &&ViewId| tabs.get(v).is_some_and(|t| t.opener == opener);
            i + 1 + w.tabs[i + 1..].iter().take_while(related).count()
        });
        w.tabs.insert(place.unwrap_or(w.tabs.len()), view);
        if !in_background || w.current == 0 {
            self.select(view);
        }
        view
    }

    fn scripts(&self) -> Vec<Script> {
        let bridge = format!("x{}", crate::random_hex());
        let (page, own) = browser_core::engine::Engine::page_scripts(&bridge);
        let ours = include_str!("page.js").replace("@SCHEME@", &self.guard.scheme).replace("@BRIDGE@", &bridge);
        // What is for the page has to listen before the other one speaks.
        vec![Script { code: page, world: World::Page }, Script { code: format!("{ours}\n{own}"), world: World::Own }]
    }

    /// Shows a tab.
    fn select(&mut self, view: ViewId) {
        let Some(window) = self.tabs.get(&view).map(|t| t.window) else { return };
        self.interrupt_hints(window);
        let used = self.number();
        let tab = self.tabs.get_mut(&view).expect("checked");
        tab.used = used;
        let later = tab.later.take();
        let w = self.windows.get_mut(&window).expect("tabs are in windows");
        if w.current != view {
            w.current = view;
            w.typed.clear();
            if w.mode == Mode::Insert {
                w.mode = Mode::Normal;
                w.interrupted = true;
            }
        }
        self.backend.show(window, view);
        if !self.is_typing(window) {
            self.backend.focus(view);
        }
        if let Some(url) = later {
            self.load(view, &url);
        }
    }

    fn load(&mut self, view: ViewId, url: &str) {
        let Some(tab) = self.tabs.get_mut(&view) else { return };
        tab.failed = None;
        tab.loading = true;
        tab.is_fresh = true;
        tab.progress = 0;
        if tab.url.is_empty() {
            tab.url = url.into();
            self.set_background(view, self.waiting_colour(url));
            let tab = self.tabs.get_mut(&view).expect("it was just there");
            let zoom = self.guard.plan(url).zoom;
            if std::mem::replace(&mut tab.zoom, zoom) != zoom {
                self.backend.zoom(view, zoom);
            }
        }
        self.backend.load(view, url);
    }

    /// Colour of the space for a page as long as there is nothing to be seen.
    fn waiting_colour(&self, url: &str) -> Colour {
        let s = &self.config.settings;
        match settings::colour(s.get("color.page.background")) {
            Some(colour) => colour,
            // The one that it is going to have.
            None if matches!(self.guard.plan(url).dark.as_str(), "css" | "force") => s.colour("dark.background"),
            // That of the engine for pages that only say that they can be dark.
            None if self.backend.prefers_dark() => 0xff12_1212,
            None => WHITE,
        }
    }

    fn set_background(&mut self, view: ViewId, colour: Colour) {
        let Some(tab) = self.tabs.get_mut(&view) else { return };
        // With one that can be looked through, the engine shows what is behind the window.
        let colour = colour | 0xff00_0000;
        if std::mem::replace(&mut tab.background, colour) != colour {
            self.backend.background(view, colour);
        }
    }

    /// What our script says about the background of a page.
    fn background_found(&mut self, view: ViewId, what: Option<&str>) {
        match what {
            // There is nothing to be seen yet.
            Some("") => {}
            // Here, the engine changes the colours, and the page does not know the new ones.
            _ if self.guard.plan(&self.guard.shown(view)).dark == "force" => self.set_background(view, self.waiting_colour(&self.guard.shown(view))),
            // Without a script, nobody knows. The engine shows texts in black then.
            _ => self.set_background(view, what.and_then(settings::colour).unwrap_or(WHITE)),
        }
    }

    fn close_tab(&mut self, view: ViewId) {
        let Some(tab) = self.tabs.remove(&view) else { return };
        if !tab.private && !matches!(tab.address(), "" | "about:blank") {
            self.closed.push((tab.address().into(), tab.title.clone()));
            if self.closed.len() > 100 {
                self.closed.remove(0);
            }
        }
        for ask in tab.asks {
            (ask.then)(self, None);
        }
        let Some(w) = self.windows.get_mut(&tab.window) else { return };
        let at = w.tabs.iter().position(|t| *t == view).unwrap_or(0);
        w.tabs.retain(|t| *t != view);
        let (is_current, is_empty) = (w.current == view, w.tabs.is_empty());
        if is_current {
            w.interrupted |= w.hints.take().is_some();
            w.current = 0;
            let tabs = &w.tabs;
            let next = match self.config.settings.get("tab.after-close") {
                "left" => tabs.get(at.saturating_sub(1)),
                "right" => tabs.get(at).or(tabs.last()),
                _ => tabs.iter().max_by_key(|t| self.tabs.get(t).map_or(0, |t| t.used)),
            };
            if let Some(next) = next.copied() {
                self.select(next);
            }
        }
        self.backend.close_view(view);
        self.guard.closed(view);
        if is_empty && !self.quitting {
            if self.set("tab.close-last") == "start-page" {
                let new = self.open_tab(tab.window, None, false);
                let url = self.start_page();
                self.load(new, &url);
            } else {
                self.close_window(tab.window);
            }
        }
        if !tab.private {
            self.forget_closed_sites();
        }
    }

    fn close_window(&mut self, window: WindowId) {
        let Some(w) = self.windows.get(&window) else { return };
        if self.windows.len() == 1 {
            return self.quit(false);
        }
        let (tabs, private) = (w.tabs.clone(), w.private);
        self.backend.close_window(window);
        let w = self.windows.remove(&window).expect("checked");
        for ask in w.asks {
            (ask.then)(self, None);
        }
        for view in tabs {
            if let Some(mut tab) = self.tabs.remove(&view) {
                for ask in std::mem::take(&mut tab.asks) {
                    (ask.then)(self, None);
                }
                if !private && is_web(tab.address()) {
                    self.closed.push((tab.address().into(), tab.title.clone()));
                }
                self.backend.close_view(view);
                self.guard.closed(view);
            }
        }
        if self.active == window {
            self.active = self.windows.keys().next().copied().unwrap_or(0);
        }
        // Pages can close windows, and where the keys go then is not up to us.
        for w in self.windows.values_mut() {
            w.interrupted = true;
        }
        self.forget_closed_sites();
    }

    /// Ends the browser, after deleting what is only kept for the session.
    fn quit(&mut self, save: bool) {
        if self.quitting {
            return;
        }
        if save || self.config.settings.is("session.restore") {
            self.save_session();
        }
        self.quitting = true;
        for window in self.windows.keys() {
            self.backend.close_window(*window);
        }
        for tab in self.tabs.values_mut() {
            tab.sites.clear();
        }
        self.forget_closed_sites();
        if self.clearing.is_empty() {
            return self.ended();
        }
        // What could not be deleted by then is deleted at the next start.
        self.after(Duration::from_secs(8), App::ended);
    }

    fn ended(&mut self) {
        self.save_history();
        if let Err(e) = self.guard.engine.save() {
            eprintln!("{e}");
        }
        self.backend.quit(0);
    }

    fn start_page(&self) -> String {
        self.address(self.set("start-page")).unwrap_or_else(|_| "browser:start".into())
    }

    // ---- Events ----

    fn event(&mut self, event: Event) {
        match event {
            Event::Wake => self.wake(),
            Event::Timer(id) => {
                if let Some(then) = self.timers.remove(&id) {
                    then(self);
                }
            }
            Event::WindowClose(w) => self.close_window(w),
            Event::WindowResized(w, width) => {
                if let Some(w) = self.windows.get_mut(&w) {
                    w.width = width;
                }
            }
            Event::WindowActive(w) => {
                if self.windows.contains_key(&w) {
                    self.enter(w);
                }
            }
            Event::Bar { window, area, line, x, button } => self.clicked(window, area as u8, line, x, button),
            Event::Input(window, text) => self.input(window, text),
            Event::Paste { window, at, text } => {
                if let Err(e) = self.paste(window, at, &text) {
                    self.error(e);
                }
            }
            Event::View(view, event) => self.view_event(view, event),
            Event::Reply { id, value, .. } => {
                if let Some(then) = self.replies.remove(&id) {
                    then(self, value);
                }
            }
            Event::Question { id, view, kind, text, details } => self.question(id, view, kind, &text, &details),
            Event::Download { id, view, size, url, name } => self.new_download(id, view, size, &url, &name),
            Event::DownloadChanged { id, state, received } => self.download_changed(id, state, received),
            Event::Cleared { id, done } => self.cleared(id, done),
        }
    }

    /// Takes over what other threads have done.
    pub fn wake(&mut self) {
        while let Ok(done) = self.work.1.try_recv() {
            done(self);
        }
        for note in self.guard.take_notes() {
            if note.what == "filled" {
                self.filled(&note.data);
                continue;
            }
            if note.what == "background" {
                let page = |url: &str| url.split('#').next().unwrap_or("").to_string();
                let views: Vec<ViewId> = self.tabs.keys().copied().filter(|v| page(&self.guard.shown(*v)) == page(&note.page)).collect();
                for view in views {
                    self.background_found(view, note.data.as_str());
                }
                continue;
            }
            let on = note.data.as_bool().unwrap_or(false);
            // Only what someone can type into can have done that.
            let window = self.active;
            let Some(view) = self.windows.get(&window).map(|w| w.current) else { continue };
            let is_current = guard::origin(&self.guard.shown(view)) == guard::origin(&note.page);
            let setting = if note.what == "click" { "insert.on-click" } else { "insert.on-focus" };
            if !is_current || !self.config.settings.is(setting) {
                continue;
            }
            match (on, self.windows[&window].mode) {
                (true, Mode::Normal) => self.set_mode(window, Mode::Insert),
                (false, Mode::Insert) if note.what == "click" => self.interrupt(window),
                _ => {}
            }
        }
    }

    fn view_event(&mut self, view: ViewId, event: ViewEvent) {
        let Some(tab) = self.tabs.get_mut(&view) else { return };
        let window = tab.window;
        let is_current = self.windows.get(&window).is_some_and(|w| w.current == view);
        match event {
            ViewEvent::Started => {
                tab.loading = true;
                tab.is_fresh = true;
                tab.progress = 0;
            }
            ViewEvent::Progress(p) => tab.progress = p,
            ViewEvent::Finished(_) => {
                tab.loading = false;
                self.ask_page(view, 0, "br.background()", move |app, found| app.background_found(view, page::read(found).as_str()));
            }
            ViewEvent::Url(url) => self.moved(view, url),
            ViewEvent::Title(title) => {
                let url = tab.url.clone();
                // Until there is a title, the engine says the address.
                let is_address = url == title || url.split_once("://").is_some_and(|(_, rest)| rest == title);
                if tab.failed.is_none() && !is_address {
                    tab.title = title.clone();
                    if !tab.private {
                        self.visit(&url, &title);
                    }
                }
            }
            ViewEvent::Hover(url) => tab.hover = url,
            ViewEvent::Scroll(percent) => tab.scroll = percent,
            ViewEvent::Audible(on) => tab.audible = on,
            ViewEvent::Found { number, of } => tab.found = Some((number, of)),
            ViewEvent::Failed { url, text, kind } => self.load_failed(view, url, text, kind),
            ViewEvent::Crashed(reason) => {
                let url = tab.address().to_string();
                self.show_failure(view, url, format!("The process of this page has ended ({reason})."));
            }
            ViewEvent::Fullscreen(on) => {
                if let Some(w) = self.windows.get_mut(&window).filter(|_| is_current) {
                    w.fullscreen = on;
                    self.backend.fullscreen(window, on);
                    self.notice(window, on.then_some(view));
                }
            }
            ViewEvent::Close => self.close_tab(view),
            ViewEvent::Print => self.message("The page would like to be printed. The command is print."),
            ViewEvent::Printed { path, done } => {
                if done { self.message(format!("printed to {path}")) } else { self.error(format!("could not print to {path}")) }
                self.printed(&path, done);
            }
            ViewEvent::Console { .. } => {}
        }
    }

    /// Tells for a while which page fills the screen.
    fn notice(&mut self, window: WindowId, view: Option<ViewId>) {
        let id = self.number();
        let text = view.and_then(|v| self.tabs.get(&v)).map(|t| {
            let who = guard::origin(&t.url).unwrap_or_else(|| "A page without an address".into());
            format!("{who} fills the screen.")
        });
        let Some(w) = self.windows.get_mut(&window) else { return };
        w.notice = text.clone().map(|t| (t, id));
        if text.is_some() {
            self.after(Duration::from_secs(6), move |app| {
                if let Some(w) = app.windows.get_mut(&window).filter(|w| w.notice.as_ref().is_some_and(|(_, i)| *i == id)) {
                    w.notice = None;
                }
            });
        }
    }

    /// Another page is shown, or the same one under another address.
    fn moved(&mut self, view: ViewId, url: String) {
        let hints = self.tabs.get(&view).map(|t| t.window);
        let Some(tab) = self.tabs.get_mut(&view) else { return };
        // The page that explains an error.
        if url.starts_with("browser:error") || (tab.failed.is_some() && url.starts_with("data:")) {
            return;
        }
        let page = |u: &str| u.split('#').next().unwrap_or("").to_string();
        let (is_new, is_first) = (page(&tab.url) != page(&url), tab.url.is_empty());
        // A page can change its own address at any moment, for example while somebody is typing.
        let is_loaded = std::mem::take(&mut tab.is_fresh);
        tab.url = url.clone();
        tab.failed = None;
        tab.hover.clear();
        if is_web(&url) && !tab.private {
            tab.sites.insert(guard::site(&url));
        }
        if !is_new {
            return;
        }
        tab.title.clear();
        if is_first {
            self.set_background(view, self.waiting_colour(&url));
        }
        let Some(tab) = self.tabs.get_mut(&view) else { return };
        tab.found = None;
        tab.zoom = self.guard.plan(&url).zoom;
        self.backend.zoom(view, tab.zoom);
        if !tab.private {
            self.visit(&url, "");
        }
        let Some(window) = hints else { return };
        if self.windows.get(&window).is_some_and(|w| w.current == view) {
            self.interrupt_hints(window);
            if is_loaded && self.config.settings.is("insert.leave-on-load") && self.windows[&window].mode == Mode::Insert {
                self.interrupt(window);
            }
        }
    }

    fn load_failed(&mut self, view: ViewId, url: String, text: String, kind: Failure) {
        let Some(tab) = self.tabs.get_mut(&view) else { return };
        if matches!(kind, Failure::Stopped | Failure::Status) {
            tab.loading = false;
            return;
        }
        let without = self.guard.instead_of(&url);
        if kind == Failure::Unseen {
            return match without {
                Some(from) => self.ask_insecure(view, from, false),
                None => self.message(format!("{url} was not loaded")),
            };
        }
        if let Some(from) = without
            && matches!(kind, Failure::Connection | Failure::Certificate | Failure::Other)
        {
            self.show_failure(view, url, format!("{text}. This address was tried with encryption first."));
            return self.ask_insecure(view, from, false);
        }
        let text = match kind {
            Failure::Blocked => {
                let reason = self.guard.requests(&url).iter().find(|e| e.blocked).map_or(String::new(), |e| e.reason.clone());
                format!("Blocked by a rule or filter: {reason}. The command trust switches filtering off for a site, and the command rule changes rules.")
            }
            _ => format!("{text}."),
        };
        self.show_failure(view, url, text);
    }

    /// Explains in the tab itself why there is no page.
    fn show_failure(&mut self, view: ViewId, url: String, text: String) {
        let html = self.failure_page(&url, &text);
        let Some(tab) = self.tabs.get_mut(&view) else { return };
        tab.loading = false;
        tab.title.clear();
        tab.failed = Some((url, text));
        self.backend.html(view, &html, "");
    }

    // ---- Keys ----

    fn mode(&self, window: WindowId) -> Mode {
        let Some(w) = self.windows.get(&window) else { return Mode::Normal };
        if self.is_typing(window) || w.prompt.is_some() {
            Mode::Prompt
        } else if w.hints.is_some() {
            Mode::Hint
        } else {
            w.mode
        }
    }

    fn set_mode(&mut self, window: WindowId, mode: Mode) {
        self.stop_hints(window);
        let Some(w) = self.windows.get_mut(&window) else { return };
        w.mode = mode;
        w.interrupted = false;
        w.typed.clear();
    }

    /// Keys are no longer for the page, or for hints, but nobody has pressed one for that.
    fn interrupt(&mut self, window: WindowId) {
        self.set_mode(window, Mode::Normal);
        if let Some(w) = self.windows.get_mut(&window) {
            w.interrupted = true;
        }
    }

    /// A window gets the keys from now on. Pages can cause that, too, by showing another window.
    fn enter(&mut self, window: WindowId) {
        let is_other = self.active != window;
        self.active = window;
        if let Some(w) = self.windows.get_mut(&window) {
            w.interrupted |= is_other;
        }
        // The pause before an answer begins again.
        if let Some(ask) = self.current_ask_mut(window).filter(|a| a.since.is_some()) {
            ask.since = Some(Instant::now());
        }
    }

    fn interrupt_hints(&mut self, window: WindowId) {
        if let Some(w) = self.windows.get_mut(&window).filter(|w| w.hints.is_some()) {
            w.interrupted = true;
            self.stop_hints(window);
        }
    }

    /// The keys for a command, if there are any.
    fn keys_for(&self, mode: Mode, commands: &[&str]) -> Option<String> {
        self.config.bindings.list(mode).find(|(_, c)| commands.contains(c)).map(|(k, _)| keys::show(k))
    }

    /// A key from the keyboard, which can be held for some time. Returns whether it is ours.
    fn key_down(&mut self, window: WindowId, key: Key, held: bool) -> bool {
        let now = Some((self.mode(window), self.choices(window).is_some()));
        let Some(w) = self.windows.get_mut(&window) else { return true };
        if !held {
            w.pressed_for = now;
        } else if w.pressed_for != now {
            // What it did has changed what keys mean. It was not pressed for that.
            return true;
        }
        self.held = held;
        let used = self.key(window, key);
        self.held = false;
        used
    }

    fn key(&mut self, window: WindowId, key: Key) -> bool {
        if self.quitting || !self.windows.contains_key(&window) {
            return true;
        }
        if self.active != window {
            self.enter(window);
        }
        let is_text = matches!(key.name, Name::Char(_)) && !key.ctrl && !key.alt && !key.meta;
        let mut mode = self.mode(window);
        if self.choices(window).is_some() {
            if is_text || matches!(key.name, Name::Return | Name::Escape) {
                self.choose(window, key);
                return true;
            }
            // Everything that cannot be meant as an answer works as usual, such as leaving the tab.
            mode = Mode::Normal;
        }
        let w = self.windows.get_mut(&window).expect("checked");
        w.presses += 1;
        let presses = w.presses;
        let before = w.typed.keys().to_vec();
        match w.typed.press(key, mode, &self.config.bindings) {
            Outcome::Run { command, count } => {
                if mode == Mode::Normal && command != "again" {
                    self.last_command = Some((command.clone(), count));
                }
                self.run(window, &command, count);
                true
            }
            Outcome::Waiting { complete } => {
                if complete {
                    let time = self.config.settings.number("key.timeout");
                    self.after(Duration::from_millis(time as u64), move |app| app.key_timeout(window, presses, mode));
                }
                true
            }
            Outcome::Unbound => match mode {
                Mode::Hint => {
                    self.hint_key(window, key);
                    true
                }
                // Letters that mean nothing must not surprise the page.
                Mode::Normal => is_text && key.name != Name::Char(' '),
                _ => {
                    // The beginning of something that was not continued is text after all.
                    if let (false, Some(view)) = (mode == Mode::Prompt, self.current(window)) {
                        for key in before {
                            self.backend.press(view, &key);
                        }
                    }
                    false
                }
            },
        }
    }

    fn key_timeout(&mut self, window: WindowId, presses: u64, mode: Mode) {
        let Some(w) = self.windows.get_mut(&window).filter(|w| w.presses == presses) else { return };
        if let Some((command, count)) = w.typed.finish(mode, &self.config.bindings) {
            self.run(window, &command, count);
        }
    }
}

/// What the backend talks to.
pub struct Shell {
    app: RefCell<App>,
    jobs: RefCell<VecDeque<Job>>,
    guard: Arc<Guard>,
    backend: Rc<dyn Backend>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

enum Job {
    Event(Event),
    Do(Then),
}

impl Shell {
    pub fn new(app: App) -> Self {
        Self { jobs: RefCell::default(), guard: app.guard.clone(), backend: app.backend.clone(), wake: app.backend.waker(), app: RefCell::new(app) }
    }

    fn add(&self, job: Job) {
        self.jobs.borrow_mut().push_back(job);
        self.work();
    }

    pub fn act(&self, then: impl FnOnce(&mut App) + 'static) {
        self.add(Job::Do(Box::new(then)));
    }

    /// For when the engine is in the middle of something. Nothing may happen to its pages then.
    fn later(&self, job: Job) {
        self.jobs.borrow_mut().push_back(job);
        (self.wake)();
    }

    fn act_later(&self, then: impl FnOnce(&mut App) + 'static) {
        self.later(Job::Do(Box::new(then)));
    }

    /// Does everything that is waiting, unless something is being done already.
    fn work(&self) {
        let Ok(mut app) = self.app.try_borrow_mut() else { return };
        loop {
            let Some(job) = self.jobs.borrow_mut().pop_front() else {
                app.show();
                // Drawing can change the size of pages, for example.
                if self.jobs.borrow().is_empty() {
                    break;
                }
                continue;
            };
            match job {
                Job::Event(event) => app.event(event),
                Job::Do(then) => then(&mut app),
            }
        }
    }
}

impl Handler for Shell {
    fn event(&self, event: Event) {
        // Our scripts ask questions about a new page before the browser has got to know it.
        if let Event::View(view, ViewEvent::Url(url)) = &event {
            self.guard.shows(*view, url);
        }
        match event {
            Event::View(..) | Event::Reply { .. } | Event::Question { .. } | Event::Download { .. } | Event::DownloadChanged { .. } | Event::Cleared { .. } => self.later(Job::Event(event)),
            _ => self.add(Job::Event(event)),
        }
    }

    fn key(&self, window: WindowId, key: &Key, held: bool) -> bool {
        // Only while a page is being asked something else, if at all.
        let Ok(mut app) = self.app.try_borrow_mut() else { return true };
        let used = app.key_down(window, *key, held);
        drop(app);
        self.work();
        used
    }

    fn navigate(&self, going: &Going) -> bool {
        let view = going.view;
        let url = going.url.to_string();
        match self.guard.decide(going) {
            Step::Go(settings) => {
                self.backend.page(view, settings);
                true
            }
            Step::GoOn => true,
            Step::Refuse => false,
            Step::Insecure => {
                self.act_later(move |app| app.ask_insecure(view, url, true));
                false
            }
            Step::External => {
                self.act_later(move |app| app.external(view, &url));
                false
            }
        }
    }

    fn open(&self, view: ViewId, url: &str, target: Target, user: bool) -> Option<ViewId> {
        let opener = self.guard.shown(view);
        if let Err(reason) = self.guard.popup(&opener, url) {
            let text = format!("blocked a new window: {url} ({reason})");
            self.act_later(move |app| app.message(text));
            return None;
        }
        let mut app = self.app.try_borrow_mut().ok()?;
        let window = app.tabs.get(&view)?.window;
        let window = if target == Target::Window && user {
            let private = app.windows[&window].private;
            let new = app.open_window(private);
            // Somebody could be typing into the page that has opened it.
            app.windows.get_mut(&new).expect("just opened").interrupted = true;
            new
        } else {
            window
        };
        let new = app.open_tab(window, Some(view), target == Target::Background);
        drop(app);
        (self.wake)();
        Some(new)
    }

    fn internal(&self, url: &str) -> Option<String> {
        self.app.try_borrow().ok()?.internal_page(url)
    }
}

impl App {
    fn question(&mut self, id: u64, view: ViewId, kind: Kind, text: &str, details: &str) {
        if !self.tabs.contains_key(&view) {
            return self.backend.answer(id, None);
        }
        self.ask_question(id, view, kind, text, details);
    }
}
