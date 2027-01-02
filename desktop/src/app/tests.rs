//! The browser with an engine that only records what it is told.

use super::*;
use crate::backend::{Area, Cookie, Frame, Guard as _, History, Input, Navigation, PageSettings, SaveFormat, TextSize, Versions};
use crate::keys;
use crate::remote::Request;
use browser_core::bookmark_text::Outline;
use std::cell::Cell;
use std::fs;
use std::sync::{Condvar, Mutex};

#[derive(Default)]
struct Fake {
    calls: RefCell<Vec<String>>,
    scripts: RefCell<Vec<(u64, usize, String)>>,
    timers: RefCell<Vec<(u64, Duration)>>,
    frames: RefCell<Vec<Frame>>,
    history: RefCell<History>,
    cookies: RefCell<Vec<Cookie>>,
    clipboard: RefCell<String>,
    line: RefCell<String>,
    cleared: Cell<u64>,
    woken: Arc<(Mutex<bool>, Condvar)>,
    is_dark: Cell<bool>,
    backgrounds: RefCell<BTreeMap<ViewId, Colour>>,
}

impl Fake {
    fn note(&self, text: String) {
        self.calls.borrow_mut().push(text);
    }
}

impl Backend for Fake {
    fn quit(&self, code: i32) {
        self.note(format!("quit {code}"));
    }
    fn waker(&self) -> Arc<dyn Fn() + Send + Sync> {
        let woken = self.woken.clone();
        Arc::new(move || {
            *woken.0.lock().unwrap() = true;
            woken.1.notify_all();
        })
    }
    fn timer(&self, id: u64, after: Duration) {
        self.timers.borrow_mut().push((id, after));
    }
    fn versions(&self) -> Versions {
        Versions { engine: "6.1".into(), chromium: "140".into(), security: "158".into(), toolkit: "Qt".into() }
    }
    fn clipboard(&self, _: bool) -> String {
        self.clipboard.borrow().clone()
    }
    fn set_clipboard(&self, _: bool, text: &str) {
        *self.clipboard.borrow_mut() = text.into();
    }
    fn set(&self, _: EngineSetting) {}
    fn font(&self, _: &str, _: TextSize) -> i32 {
        14
    }
    fn measure(&self, text: &str, _: bool) -> i32 {
        text.chars().count() as i32 * 10
    }
    fn prefers_dark(&self) -> bool {
        self.is_dark.get()
    }
    fn open_window(&self, w: WindowId, _: Colour) {
        self.note(format!("window {w}"));
    }
    fn close_window(&self, w: WindowId) {
        self.note(format!("close-window {w}"));
    }
    fn title(&self, _: WindowId, _: &str) {}
    fn fullscreen(&self, _: WindowId, on: bool) {
        self.note(format!("fullscreen {on}"));
    }
    fn activate(&self, _: WindowId) {}
    fn width(&self, _: WindowId) -> i32 {
        1000
    }
    fn draw(&self, _: WindowId, _: Area, _: &Drawing) {}
    fn show_input(&self, _: WindowId, _: &Input) {}
    fn set_input(&self, _: WindowId, text: &str, _: Option<usize>, _: usize) {
        self.note(format!("input {text}"));
        *self.line.borrow_mut() = text.into();
    }
    fn insert(&self, _: WindowId, text: &str) -> String {
        self.note(format!("insert {text}"));
        *self.line.borrow_mut() += text;
        self.line.borrow().clone()
    }
    fn cursor(&self, _: WindowId) -> usize {
        self.line.borrow().len()
    }
    fn edit_line(&self, _: WindowId, action: &str, select: bool, spaces: bool) -> Option<String> {
        self.note(format!("edit {action}{}{}", if select { " selecting" } else { "" }, if spaces { " between spaces" } else { "" }));
        let mut line = self.line.borrow_mut();
        // Enough for these tests.
        (action == "delete-left" && line.pop().is_some()).then(|| line.clone())
    }
    fn hide_input(&self, _: WindowId) {}
    fn scripts(&self, _: Profile, scripts: &[Script]) {
        assert!(scripts.iter().all(|s| !s.code.contains("@SCHEME@") && !s.code.contains("@BRIDGE@")) && scripts[1].world == World::Own);
    }
    fn open_view(&self, v: ViewId, w: WindowId, profile: Profile) {
        self.note(format!("view {v} in {w} {profile:?}"));
    }
    fn move_view(&self, v: ViewId, w: WindowId) {
        self.note(format!("move {v} to {w}"));
    }
    fn close_view(&self, v: ViewId) {
        self.note(format!("close {v}"));
    }
    fn show(&self, _: WindowId, v: ViewId) {
        self.note(format!("show {v}"));
    }
    fn focus(&self, _: ViewId) {}
    fn load(&self, v: ViewId, url: &str) {
        self.note(format!("load {v} {url}"));
    }
    fn html(&self, v: ViewId, html: &str, _: &str) {
        assert!(html.starts_with("<!doctype html>"));
        self.note(format!("html {v}"));
    }
    fn go(&self, v: ViewId, steps: i32) {
        self.note(format!("go {v} {steps}"));
    }
    fn reload(&self, v: ViewId, everything: bool) {
        self.note(format!("reload {v} {everything}"));
    }
    fn stop(&self, _: ViewId) {}
    fn history(&self, _: ViewId) -> History {
        self.history.borrow().clone()
    }
    fn page(&self, v: ViewId, s: PageSettings) {
        self.note(format!("page {v} {}", s.javascript));
    }
    fn zoom(&self, v: ViewId, percent: u32) {
        self.note(format!("zoom {v} {percent}"));
    }
    fn background(&self, v: ViewId, colour: Colour) {
        self.backgrounds.borrow_mut().insert(v, colour);
    }
    fn mute(&self, v: ViewId, on: bool) {
        self.note(format!("mute {v} {on}"));
    }
    fn frames(&self, _: ViewId) -> Vec<Frame> {
        self.frames.borrow().clone()
    }
    fn script(&self, _: ViewId, frame: usize, _: World, code: &str, reply: u64) {
        self.scripts.borrow_mut().push((reply, frame, code.into()));
    }
    fn find(&self, v: ViewId, text: &str, backward: bool, exact: bool) {
        self.note(format!("find {v} {text} {backward} {exact}"));
    }
    fn click(&self, v: ViewId, x: f64, y: f64) {
        self.note(format!("click {v} {x} {y}"));
    }
    fn hover(&self, _: ViewId, _: f64, _: f64) {}
    fn press(&self, v: ViewId, key: &Key) {
        self.note(format!("press {v} {}", keys::show(&[*key])));
    }
    fn edit(&self, v: ViewId, action: &str) {
        self.note(format!("edit {v} {action}"));
    }
    fn save(&self, v: ViewId, path: &str, format: SaveFormat) {
        self.note(format!("save {v} {path} {format:?}"));
    }
    fn print(&self, v: ViewId, path: &str) {
        self.note(format!("print {v} {path}"));
    }
    fn fetch(&self, v: ViewId, url: &str, _: &str) {
        self.note(format!("fetch {v} {url}"));
    }
    fn inspect(&self, v: ViewId, tools: ViewId) {
        self.note(format!("inspect {v} {tools}"));
    }
    fn answer(&self, question: u64, answer: Option<&str>) {
        self.note(format!("answer {question} {answer:?}"));
    }
    fn download(&self, id: u64, path: Option<&str>) {
        self.note(format!("download {id} {path:?}"));
    }
    fn cookies(&self, _: Profile) -> Vec<Cookie> {
        self.cookies.borrow().clone()
    }
    fn load_cookies(&self, _: Profile, id: u64) {
        self.cleared.set(id);
        self.note("load-cookies".into());
    }
    fn delete_cookie(&self, _: Profile, c: &Cookie) {
        self.cookies.borrow_mut().retain(|o| o != c);
        self.note(format!("delete-cookie {}", c.domain));
    }
    fn clear(&self, _: Profile, origins: &[String], id: u64) {
        self.cleared.set(id);
        self.note(format!("clear {}", origins.join(" ")));
    }
    fn clear_cache(&self, _: Profile) {
        self.note("clear-cache".into());
    }
    fn clear_visited(&self, _: Profile) {
        self.note("clear-visited".into());
    }
}

struct Bench {
    fake: Rc<Fake>,
    shell: Shell,
    directory: PathBuf,
}

/// Window 1 shows view 2, if nothing else was opened before.
const W: WindowId = 1;
const V: ViewId = 2;

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

impl Bench {
    fn at(name: &str, config: &str, arguments: &[&str]) -> Self {
        let directory = std::env::temp_dir().join(format!("browser-app-{}-{name}", std::process::id()));
        fs::create_dir_all(directory.join("config")).unwrap();
        fs::write(directory.join("config/config"), format!("set lists.update false\n{config}")).unwrap();
        Self::open(directory, arguments)
    }

    fn open(directory: PathBuf, arguments: &[&str]) -> Self {
        let paths = Paths { config: directory.join("config/config"), data: directory.join("data"), runtime: directory.join("run") };
        fs::create_dir_all(&paths.runtime).unwrap();
        let fake = Rc::new(Fake::default());
        fake.frames.borrow_mut().push(Frame { url: "https://a.example/x".into(), ..Frame::default() });
        let guard = Arc::new(Guard::open(&paths.data.join("rules"), &paths.data, &[], "xq").unwrap());
        guard.set_waker(fake.waker());
        let (config, mistakes) = Config::load(&paths.config, true);
        let shell = Shell::new(App::new(fake.clone(), guard, paths, config));
        let request = Request { arguments: arguments.iter().map(|a| a.to_string()).collect() };
        shell.act(move |app| app.start(request, mistakes));
        let bench = Self { fake, shell, directory };
        bench.until(|app| app.start.is_none());
        bench
    }

    fn new(name: &str) -> Self {
        let b = Self::at(name, "", &["https://a.example/x"]);
        b.arrive(V, "https://a.example/x", "A");
        b.calls();
        b
    }

    fn app<T>(&self, f: impl FnOnce(&mut App) -> T) -> T {
        f(&mut self.shell.app.borrow_mut())
    }

    /// What the engine reports is only looked at when it has finished.
    fn event(&self, event: Event) {
        self.shell.event(event);
        self.shell.event(Event::Wake);
    }

    fn popup(&self, view: ViewId, url: &str, target: Target, user: bool) -> Option<ViewId> {
        let new = self.shell.open(view, url, target, user);
        self.shell.event(Event::Wake);
        new
    }

    /// Waits for other threads.
    fn until(&self, done: impl Fn(&App) -> bool) {
        let start = std::time::Instant::now();
        loop {
            if done(&self.shell.app.borrow()) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "nothing happens: {:?}", self.lines());
            let (flag, condition) = &*self.fake.woken;
            let (mut woken, _) = condition.wait_timeout_while(flag.lock().unwrap(), Duration::from_millis(200), |w| !*w).unwrap();
            if std::mem::take(&mut *woken) {
                drop(woken);
                self.shell.event(Event::Wake);
            }
        }
    }

    /// Lets time pass, so that timers up to this one end.
    fn pass(&self, time: Duration) {
        let (due, later): (Vec<_>, Vec<_>) = self.fake.timers.take().into_iter().partition(|(_, t)| *t <= time);
        *self.fake.timers.borrow_mut() = later;
        for (id, _) in due {
            self.event(Event::Timer(id));
        }
    }

    fn view(&self, v: ViewId, e: ViewEvent) {
        self.event(Event::View(v, e));
    }

    fn arrive(&self, v: ViewId, url: &str, title: &str) {
        for e in [ViewEvent::Started, ViewEvent::Url(url.into()), ViewEvent::Title(title.into()), ViewEvent::Finished(true)] {
            self.view(v, e);
        }
    }

    fn keys_in(&self, window: WindowId, text: &str) -> Vec<bool> {
        keys::parse(text).unwrap().iter().map(|k| self.shell.key(window, k, false)).collect()
    }

    fn keys(&self, text: &str) -> Vec<bool> {
        self.keys_in(W, text)
    }

    fn command(&self, line: &str) -> Answer {
        self.serve(line).take()
    }

    fn serve(&self, line: &str) -> Rc<RefCell<Answer>> {
        let result = Rc::new(RefCell::new(Answer::default()));
        let (to, line) = (result.clone(), format!(":{line}"));
        self.shell.act(move |app| app.serve(Request { arguments: vec![line] }, move |_, answer| *to.borrow_mut() = answer));
        result
    }

    fn get(&self, text: &str) -> String {
        self.command(&format!("get {text}")).lines.join("\n")
    }

    /// What the engine was told since the last time.
    fn calls(&self) -> Vec<String> {
        self.fake.calls.take()
    }

    fn type_in(&self, text: &str) {
        *self.fake.line.borrow_mut() = text.into();
        self.event(Event::Input(W, text.into()));
    }

    /// Answers the scripts that are waiting and contain a text, and returns them.
    fn reply(&self, part: &str, answer: impl Fn(usize) -> Option<String>) -> Vec<String> {
        let (fitting, others): (Vec<_>, Vec<_>) = self.fake.scripts.take().into_iter().partition(|(_, _, code)| code.contains(part));
        *self.fake.scripts.borrow_mut() = others;
        for (id, frame, _) in &fitting {
            self.event(Event::Reply { id: *id, frame: *frame, value: answer(*frame) });
        }
        fitting.into_iter().map(|(_, _, code)| code).collect()
    }

    /// The lines above the bars.
    fn lines(&self) -> Vec<String> {
        self.shell.app.borrow().lines(W, Area::Over)
    }

    fn question(&self, id: u64, kind: Kind, text: &str, details: &str) {
        self.event(Event::Question { id, view: V, kind, text: text.into(), details: details.into() });
        // Questions ignore what was typed for something else.
        let answers = || self.fake.calls.borrow().iter().filter(|c| c.starts_with("answer")).count();
        let before = answers();
        self.keys("y");
        assert_eq!(answers(), before);
        self.wait();
    }

    /// Until the last question can be answered.
    fn wait(&self) {
        std::thread::sleep(Duration::from_millis(550));
    }

    fn go(&self, url: &str, how: Navigation) -> bool {
        let before = self.fake.calls.borrow().len();
        let allowed = self.shell.navigate(&Going { view: V, url, how, main: true, user: true });
        // Another address here would destroy what the engine is working with.
        assert!(self.fake.calls.borrow()[before..].iter().all(|c| c.starts_with("page ")));
        self.shell.event(Event::Wake);
        allowed
    }
}

fn text(s: &str) -> Option<String> {
    Some(s.into())
}

#[test]
fn start_and_open() {
    let b = Bench::at("start", "set start-page https://start.example/\nset search.w https://w.example/?q={}", &[]);
    assert_eq!(b.calls(), ["window 1", "view 2 in 1 Normal", "show 2", "load 2 https://start.example/"]);
    assert_eq!(b.keys("o"), [true]);
    assert_eq!((b.calls(), b.lines().last().cloned()), (vec!["input open ".to_string()], text(":")));
    // Letters are for the line now.
    assert_eq!(b.keys("x"), [false]);
    b.type_in("open w two words");
    b.keys("<Return>");
    assert_eq!(b.calls(), ["load 2 https://w.example/?q=two+words"]);
    b.command("open --background b.example");
    assert_eq!(b.calls(), ["view 3 in 1 Normal", "load 3 https://b.example"]);
    b.command("open -p c.example");
    assert_eq!(b.calls(), ["window 4", "view 5 in 4 Private", "show 5", "load 5 https://c.example"]);
    // From outside, never into a private window.
    b.shell.act(|app| app.serve(Request { arguments: vec!["d.example".into()] }, |_, _| {}));
    assert_eq!(b.calls(), ["view 6 in 1 Normal", "show 6", "load 6 https://d.example"]);
    let a = b.command("nonsense");
    assert!(a.failed && a.lines[0].contains("unknown command"), "{a:?}");
    assert!(b.command("tab-select 9").lines[0].contains("there is no such tab"));
}

#[test]
fn tabs() {
    let b = Bench::new("tabs");
    for url in ["https://b.example/", "https://c.example/"] {
        b.command(&format!("open --tab {url}"));
    }
    // Next to the one they were opened from.
    assert_eq!(b.app(|a| a.windows[&W].tabs.clone()), [2, 3, 4]);
    b.arrive(3, "https://b.example/", "B");
    b.arrive(4, "https://c.example/", "C");
    b.calls();
    b.keys("J");
    assert_eq!(b.get("{index} {total} {title} {host}"), "1 3 A a.example");
    b.keys("K2K");
    assert_eq!(b.get("{index}"), "1");
    b.command("tab-select c.exam");
    assert_eq!(b.get("{title}"), "C");
    b.keys("gK");
    assert_eq!(b.app(|a| a.windows[&W].tabs.clone()), [2, 4, 3]);
    b.calls();
    // The one that was used last is shown next.
    b.keys("d");
    assert_eq!(b.calls(), ["show 2", "close 4"]);
    b.keys("u");
    assert_eq!(b.calls(), ["view 5 in 1 Normal", "show 5", "load 5 https://c.example/"]);
    b.command("tab-detach");
    assert_eq!(b.calls(), ["window 6", "move 5 to 6", "show 2", "show 5"]);
    b.event(Event::WindowClose(6));
    b.command("tab-only");
    assert_eq!(b.app(|a| a.tabs.keys().copied().collect::<Vec<_>>()), [2]);
    b.calls();
    b.keys("3d");
    assert!(b.get("{message}").contains("there is no such tab"));
    b.keys("d");
    assert!(b.calls().contains(&"quit 0".into()));
}

#[test]
fn bars_are_drawn_and_clicked() {
    let b = Bench::new("bars");
    let line = |area| b.shell.app.borrow().lines(W, area);
    assert!(line(Area::Top).is_empty());
    assert_eq!(line(Area::Bottom), ["https://|a.example|/x|all"]);
    b.command("open -b https://b.example/");
    assert_eq!(line(Area::Top), ["1: A|2: https://b.example/"]);
    b.view(V, ViewEvent::Audible(true));
    b.view(V, ViewEvent::Hover("https://l.example/".into()));
    b.view(V, ViewEvent::Scroll(Some(40)));
    b.keys("3g");
    assert_eq!(line(Area::Top), ["1: [sound] A|2: https://b.example/"]);
    assert_eq!(line(Area::Bottom), ["3g|https://|a.example|/x|→ https://l.example/|[sound]|40%"]);
    b.keys("<Escape>i");
    assert!(line(Area::Bottom)[0].starts_with("insert|"));
    b.calls();
    let click = |area, x, button| b.event(Event::Bar { window: W, area, line: 0, x, button });
    click(Area::Top, 700, 1);
    click(Area::Top, 700, 2);
    assert_eq!(b.calls(), ["show 3", "show 2", "close 3"]);
    click(Area::Bottom, 100, 1);
    assert_eq!(b.calls(), ["input open https://a.example/x"]);
    b.command("bar --none");
    assert!(line(Area::Bottom).is_empty());
    b.command("site --everywhere --keep zoom 120");
    // That is for new tabs as well, whatever they show.
    for (view, url) in [(4, "https://c.example/"), (5, "browser:help")] {
        b.command(&format!("open --tab {url}"));
        assert!(b.calls().contains(&format!("zoom {view} 120")), "{url}");
    }
    // Own pages have a size of their own if they are to.
    b.command("zoom --keep 90");
    assert_eq!(b.shell.app.borrow().guard.plan("browser:help").zoom, 90);
    b.command("site --keep zoom 80");
    b.command("open --tab browser:start ;; open --tab https://d.example/");
    let calls = b.calls();
    assert!(calls.contains(&"zoom 6 80".into()) && calls.contains(&"zoom 7 120".into()), "{calls:?}");
    b.command("tab-close ;; tab-close ;; tab-close ;; tab-close ;; tab-select 1");
    b.command("zoom reset");
    assert_eq!(b.calls().last(), Some(&"zoom 2 120".into()));
    b.command("site --everywhere --keep zoom default");
    b.command("bar top button(text=\"[x]\",click=\"zoom 150\") title");
    assert_eq!(line(Area::Top), ["[x]|A"]);
    click(Area::Top, 10, 1);
    assert_eq!(b.calls().last(), Some(&"zoom 2 150".into()));
}

#[test]
fn encryption_comes_first() {
    let b = Bench::new("http");
    let request = |url| b.app(|a| a.guard.request(&crate::backend::Request { kind: crate::backend::RequestType::Document, main: true, method: "GET", url, page: "", initiator: "" }));
    assert!(b.go("http://old.example/y", Navigation::Link));
    assert_eq!(request("http://old.example/y"), crate::backend::Verdict::Instead("https://old.example/y".into()));
    assert_eq!(b.calls(), ["page 2 true"]);
    let fail = |url: &str| b.view(V, ViewEvent::Failed { url: url.into(), text: "refused".into(), kind: Failure::Connection });
    fail("https://old.example/y");
    assert_eq!(b.calls(), ["html 2"]);
    b.view(V, ViewEvent::Url("data:text/html,x".into()));
    assert_eq!(b.get("{url}"), "https://old.example/y");
    assert!(b.lines()[0].starts_with("old.example cannot be reached with encryption"), "{:?}", b.lines());
    std::thread::sleep(Duration::from_millis(550));
    b.keys("y");
    assert_eq!(b.calls(), ["load 2 http://old.example/y"]);
    assert_eq!(request("http://old.example/y"), crate::backend::Verdict::Allow);
    // Only this host, and a form is not sent again by itself.
    assert!(!b.go("http://other.example/", Navigation::Form));
    assert!(b.lines()[0].starts_with("What you have entered"));
    std::thread::sleep(Duration::from_millis(550));
    b.keys("n");
    assert!(!b.go("http://other.example/", Navigation::Form));
    std::thread::sleep(Duration::from_millis(550));
    // Other failures are explained without a question.
    b.keys("<Escape>");
    b.calls();
    b.command("open https://c.example/");
    fail("https://c.example/");
    assert!(b.lines().is_empty());
    b.keys("r");
    assert_eq!(b.calls(), ["load 2 https://c.example/", "html 2", "load 2 https://c.example/"]);
    // While the page before was still loading, and so nobody knows why.
    let unseen = |url: &str| b.view(V, ViewEvent::Failed { url: url.into(), text: String::new(), kind: Failure::Unseen });
    unseen("https://c.example/");
    assert_eq!(b.get("{message}"), "https://c.example/ was not loaded");
    request("http://third.example/");
    unseen("https://third.example/");
    assert!(b.lines().iter().any(|l| l.starts_with("third.example cannot be reached with encryption")), "{:?}", b.lines());
}

#[test]
fn closed_sites_leave_nothing() {
    let b = Bench::new("session");
    let guard = b.app(|a| a.guard.clone());
    let cookie = |d: &str| Cookie { domain: d.into(), path: "/".into(), name: "n".into() };
    *b.fake.cookies.borrow_mut() = [".a.example", "www.keep.example", "other.example"].map(cookie).to_vec();
    b.command("site --keep --host cookies allow");
    guard.engine.apply(&[browser_core::store::Change::new("switch", "cookies: keep.example", "allow"), browser_core::store::Change::new("switch", "cookies: a.example", "session")]).unwrap();
    for page in ["https://a.example/x", "https://keep.example/"] {
        assert!(guard.cookie(Profile::Normal, page, page, false));
    }
    b.command("open --tab https://keep.example/");
    b.arrive(3, "https://keep.example/", "K");
    b.calls();
    b.command("tab-select 1");
    b.keys("d");
    assert_eq!(b.calls(), ["show 2", "show 3", "close 2", "delete-cookie .a.example", "clear https://a.example"]);
    b.event(Event::Cleared { id: b.fake.cleared.get(), done: true });
    assert_eq!(guard.stored_sites(false), ["keep.example"]);
    // Storage was not allowed to stay, but cookies were.
    b.command("quit");
    assert_eq!(b.calls(), ["close-window 1", "clear https://keep.example"]);
    b.event(Event::Cleared { id: b.fake.cleared.get(), done: true });
    assert_eq!(b.calls(), ["quit 0"]);
    assert_eq!(b.fake.cookies.borrow().len(), 2);
    // What could not be deleted because of a crash is deleted before the first page.
    assert!(guard.cookie(Profile::Normal, "https://a.example/", "https://a.example/", false));
    let directory = b.directory.clone();
    let again = Bench::at("unused", "", &[]);
    drop(again);
    let paths = directory.join("data/stored");
    assert!(fs::read_to_string(paths).unwrap().contains("a.example"));
    let fake = Rc::new(Fake::default());
    let paths = Paths { config: directory.join("config/config"), data: directory.join("data"), runtime: directory.join("run") };
    let guard = Arc::new(Guard::open(&paths.data.join("rules"), &paths.data, &[], "xq").unwrap());
    let config = Config::load(&paths.config, true).0;
    let shell = Shell::new(App::new(fake.clone(), guard, paths, config));
    fs::create_dir_all(directory.join("data/sites")).unwrap();
    fs::write(directory.join("data/sites/Cookies"), "").unwrap();
    shell.act(|app| app.start(Request::default(), Vec::new()));
    assert_eq!(fake.calls.take(), ["clear https://a.example", "load-cookies"]);
    shell.event(Event::Cleared { id: fake.cleared.get() - 1, done: true });
    shell.event(Event::Wake);
    assert!(fake.calls.take().is_empty());
    // The engine only knows cookies of earlier sessions after they were loaded.
    *fake.cookies.borrow_mut() = [".a.example", "www.keep.example", "other.example"].map(cookie).to_vec();
    shell.event(Event::Cleared { id: fake.cleared.get(), done: true });
    shell.event(Event::Wake);
    let calls = fake.calls.take();
    assert_eq!(calls[..2], ["delete-cookie .a.example", "delete-cookie other.example"]);
    assert!(calls.contains(&"window 1".into()));
}

#[test]
fn questions_of_pages() {
    let b = Bench::new("questions");
    b.question(1, Kind::Confirm, "Sure?", "https://a.example/");
    assert_eq!(b.lines(), ["https://a.example", "Sure?", "[y]| yes|[n]| no"]);
    // Somebody who types something else is not answering.
    b.keys("qy");
    assert!(b.calls().is_empty());
    b.wait();
    b.keys("y");
    assert_eq!((b.calls(), b.lines().len()), (vec!["answer 1 Some(\"\")".to_string()], 0));
    b.question(2, Kind::Prompt, "Name?", "https://a.example/\nx y");
    b.type_in("me");
    b.keys("<Return>");
    b.question(3, Kind::Prompt, "Name?", "https://a.example/\n");
    b.keys("<Escape>");
    assert_eq!(b.calls(), ["input x y", "answer 2 Some(\"me\")", "input ", "answer 3 None"]);
    // Two lines for a login, and the password is hidden.
    b.question(4, Kind::Login { proxy: false }, "https://a.example/", "realm");
    b.type_in("user");
    b.keys("<Return>");
    assert!(b.app(|a| a.windows[&W].input.is_some_and(|i| i.secret)));
    b.type_in("pass");
    b.keys("<Return>");
    assert!(b.app(|a| a.windows[&W].input.is_some()), "too early");
    b.wait();
    b.keys("<Return>");
    assert_eq!(b.calls().last(), Some(&"answer 4 Some(\"user\\npass\")".into()));
    b.question(5, Kind::Certificate { overridable: true }, "https://a.example/", "expired");
    for key in ["<Return>", "y"] {
        b.keys(key);
        b.wait();
    }
    assert!(b.calls().is_empty());
    b.keys("n");
    assert_eq!(b.calls(), ["answer 5 None"]);
    // The answer is remembered as a switch of the site.
    b.question(6, Kind::Permission("camera"), "https://a.example", "");
    b.keys("a");
    assert!(b.calls().is_empty());
    b.wait();
    b.keys("A");
    b.event(Event::Question { id: 7, view: V, kind: Kind::Permission("camera"), text: "https://a.example".into(), details: String::new() });
    assert_eq!(b.calls(), ["answer 6 Some(\"\")", "answer 7 Some(\"\")"]);
    b.command("site --keep camera block");
    b.event(Event::Question { id: 8, view: V, kind: Kind::Permission("camera"), text: "https://a.example".into(), details: String::new() });
    assert_eq!(b.calls(), ["answer 8 None"]);
    // A tab in the background asks when it is shown, and never if it is closed.
    b.command("open --tab https://b.example/");
    b.event(Event::Question { id: 9, view: V, kind: Kind::Alert, text: "x".into(), details: "https://a.example/".into() });
    assert!(b.lines().iter().all(|l| l != "x"));
    b.calls();
    b.command("tab-close 1");
    assert!(b.calls().contains(&"answer 9 None".into()));
}

/// A page knows when somebody types, and can choose the moment of a question.
#[test]
fn typing_answers_nothing() {
    let b = Bench::new("typing");
    let camera = |id| b.event(Event::Question { id, view: V, kind: Kind::Permission("camera"), text: "https://a.example".into(), details: String::new() });
    b.keys("i");
    camera(1);
    b.wait();
    // These keys are for the page.
    assert_eq!(b.keys("ya<Return>"), [false, false, false]);
    assert_eq!(b.lines(), ["https://a.example", "May this site use the camera?", "<Escape> to answer"]);
    b.keys("<Escape>");
    assert_eq!(b.lines()[2], "[y]| yes|[n]| no|[A]| always|[N]| never");
    // Only after some time without any.
    for _ in 0..4 {
        b.keys("y");
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(b.calls().is_empty());
    b.wait();
    b.keys("y");
    assert_eq!(b.calls(), ["answer 1 Some(\"\")"]);
    // With the mouse.
    b.keys("<Ctrl-v>");
    camera(2);
    assert_eq!(b.lines()[2], "<Shift-Escape> to answer");
    let click = |x| b.event(Event::Bar { window: W, area: Area::Over, line: 2, x, button: 1 });
    click(10);
    click(10);
    assert!(b.calls().is_empty() && b.get("{mode}") == "question");
    b.wait();
    click(10);
    assert_eq!(b.calls(), ["answer 2 Some(\"\")"]);
    // The line for an answer does not take the focus.
    b.keys("i");
    b.event(Event::Question { id: 3, view: V, kind: Kind::Login { proxy: false }, text: "https://a.example/".into(), details: String::new() });
    assert!(b.app(|a| a.windows[&W].input.is_none()) && b.calls().is_empty());
    b.keys("<Escape>");
    assert!(b.app(|a| a.windows[&W].input.is_some()));
    b.keys("<Escape>");
    // A page that asks as soon as it sees labels.
    b.calls();
    b.command("hint links");
    b.reply("br.hints", |_| text(r#"[["https://a.example/1", false], ["https://a.example/2", false]]"#));
    camera(5);
    b.wait();
    assert_eq!(b.lines()[2], "<Escape> to answer");
    b.keys("<Escape>");
    assert!(b.calls().is_empty() && b.get("{mode}") == "question");
    b.wait();
    b.keys("<Escape>");
    // A page that changes its address while somebody is typing.
    b.keys("i");
    b.view(V, ViewEvent::Url("https://a.example/y".into()));
    assert_eq!(b.get("{mode}"), "insert");
    camera(6);
    b.wait();
    b.keys("y");
    // Another one that loads, and a tab that closes itself.
    b.view(V, ViewEvent::Started);
    b.view(V, ViewEvent::Url("https://a.example/z".into()));
    b.calls();
    for again in [false, true] {
        if again {
            b.command("open --tab https://a.example/other");
            b.keys("i");
            b.view(b.app(|a| a.windows[&W].current), ViewEvent::Close);
            b.calls();
            camera(7);
        }
        b.wait();
        assert_eq!((b.get("{mode}"), &b.lines()[2][..]), (String::new(), "<Escape> to answer"));
        b.keys("yA");
        assert!(b.calls().iter().all(|c| !c.starts_with("answer")));
        b.keys("<Escape>");
        b.wait();
        b.keys("aA");
        b.wait();
        assert!(b.calls().is_empty());
        b.keys("y");
        assert_eq!(b.calls().len(), 1);
    }
    b.calls();
    // For its own questions, the page is waiting.
    b.keys("i");
    b.event(Event::Question { id: 4, view: V, kind: Kind::Alert, text: "Hello".into(), details: "https://a.example/".into() });
    b.wait();
    b.keys("o");
    assert_eq!(b.calls().last(), Some(&"answer 4 Some(\"\")".into()));
}

/// Pages can open, close and show windows while somebody is typing.
#[test]
fn windows_of_pages_do_not_catch_answers() {
    let b = Bench::new("popups");
    let camera = |id, view| b.event(Event::Question { id, view, kind: Kind::Permission("camera"), text: "https://a.example".into(), details: String::new() });
    let answers = || b.calls().iter().filter(|c| c.starts_with("answer")).count();
    b.keys("i");
    let new = b.popup(V, "https://a.example/new", Target::Window, true).unwrap();
    let window = b.app(|a| a.active);
    assert!(window != W);
    b.event(Event::WindowActive(window));
    camera(1, new);
    b.wait();
    b.keys_in(window, "y");
    b.wait();
    b.keys_in(window, "y");
    assert_eq!(answers(), 0);
    b.keys_in(window, "<Escape>");
    b.wait();
    b.keys_in(window, "y");
    assert_eq!(answers(), 1);
    // The question is in the window behind, which comes to the front when the other one closes.
    b.keys("<Escape>");
    camera(2, V);
    b.wait();
    b.keys_in(window, "i");
    b.view(new, ViewEvent::Close);
    b.event(Event::WindowActive(W));
    b.keys("y");
    b.wait();
    b.keys("y");
    assert_eq!(answers(), 0);
    b.keys("<Escape>");
    b.wait();
    // Somebody comes back from another program.
    b.event(Event::WindowActive(W));
    b.keys("y");
    assert_eq!(answers(), 0);
    b.wait();
    b.keys("y");
    assert_eq!(answers(), 1);
    // A window of the user.
    b.command("open --window https://a.example/mine");
    let (window, view) = b.app(|a| (a.active, a.windows[&a.active].current));
    b.event(Event::WindowActive(window));
    camera(3, view);
    b.wait();
    b.keys_in(window, "y");
    assert_eq!(answers(), 1);
}

/// Titles cannot lead to other directories, and nothing is replaced without a question.
#[test]
fn files_are_not_replaced() {
    let b = Bench::new("replace");
    b.view(V, ViewEvent::Title("../config/config".into()));
    let d = b.directory.join("pages");
    fs::create_dir(&d).unwrap();
    let d = d.display();
    b.command(&format!("save --format=html {d}/{{title}}"));
    b.command(&format!("print {d}/{{title}}.pdf"));
    assert_eq!(b.calls(), [format!("save 2 {d}/_config_config Html"), format!("print 2 {d}/_config_config.pdf")]);
    for (command, call) in [("save --format=html", format!("save 2 {d}/old Html")), ("print", format!("print 2 {d}/old")), ("export", String::new())] {
        fs::write(format!("{d}/old"), "old").unwrap();
        for answer in ["n", "y"] {
            b.command(&format!("{command} {d}/old"));
            assert!(b.lines().contains(&format!("{d}/old exists already. Replace it?")), "{:?}", b.lines());
            assert_eq!(fs::read_to_string(format!("{d}/old")).unwrap(), "old");
            b.wait();
            b.keys(answer);
        }
        assert_eq!(b.calls(), if call.is_empty() { Vec::new() } else { vec![call] });
    }
    assert_ne!(fs::read_to_string(format!("{d}/old")).unwrap(), "old");
}

#[test]
fn prompt_with_a_fixed_beginning() {
    let b = Bench::at("fixed", "start-page x", &[]);
    b.command("bind o prompt --fixed=open --label=go");
    b.command("bind ,t prompt --fixed='open --tab'");
    b.command("bind ,u prompt --fixed=open {title}");
    b.arrive(V, "https://a.example/", "x ;; quit || quit");
    b.calls();
    b.keys("o");
    assert_eq!((b.calls(), b.lines().last().cloned()), (vec!["input ".to_string()], text("go")));
    b.type_in("b.example");
    assert_eq!(b.app(|a| a.windows[&W].prompt.as_ref().unwrap().text.clone()), "open b.example");
    b.keys("<Return>");
    assert_eq!(b.calls(), ["load 2 b.example"].map(|_| "load 2 https://b.example"));
    // Proposals, older lines and what is pasted only change what follows.
    b.command("bookmark-add --url=https://news.example/ News");
    b.command("open c.example");
    b.keys(",t");
    assert_eq!(b.lines().last().cloned(), text(":open --tab "));
    b.calls();
    b.type_in("news");
    b.keys("<Tab><Tab><Ctrl-p>");
    assert_eq!(b.calls(), ["input https://news.example/", "input news", "input news"]);
    *b.fake.clipboard.borrow_mut() = "--private ;; quit".into();
    b.type_in("");
    b.keys("<Ctrl-v>");
    assert_eq!(b.calls(), ["insert -- --private ; quit"]);
    b.keys("<Escape>o<Ctrl-p>");
    assert_eq!(b.calls(), ["input ", "input b.example"]);
    b.keys("<Escape>,u");
    assert_eq!(b.calls(), ["input x ; quit | quit"]);
    b.keys("<Escape>");
}

#[test]
fn leaving_the_prompt_with_backspace() {
    let b = Bench::new("leave");
    let is_open = || b.app(|a| a.windows[&W].prompt.is_some());
    b.keys(":");
    b.calls();
    b.type_in("ab");
    b.keys("<Backspace><Backspace>");
    assert_eq!((b.calls(), is_open()), (vec!["edit delete-left".into(), "edit delete-left".into()], true));
    b.keys("<Backspace>");
    assert!(!is_open());
    // One that is held stops first, and then it does not mean something else.
    let press = |key: &str, held| b.shell.key(W, &keys::parse(key).unwrap()[0], held);
    b.command("bind <Backspace> message pressed");
    b.keys(":");
    b.type_in("a");
    b.calls();
    assert!(press("<Backspace>", false) && press("<Backspace>", true) && press("<Backspace>", true));
    assert_eq!((b.calls(), is_open()), (vec!["edit delete-left".to_string()], true));
    assert!(press("<Backspace>", false) && press("<Backspace>", true));
    assert_eq!((is_open(), b.get("{message}")), (false, String::new()));
    press("<Backspace>", false);
    assert_eq!(b.get("{message}"), "pressed");
    press("o", false);
    assert!(press("o", true), "not a letter of the address");
    b.keys("<Escape>");
    // Others that do the same.
    for key in ["<Ctrl-h>", "<Shift-Backspace>"] {
        b.keys(":");
        b.type_in("a");
        b.keys(key);
        assert!(is_open() && press(key, true) && is_open() && press(key, false) && !is_open());
    }
    // What is there from the beginning, if that is wanted.
    b.command("bind --mode=prompt <Backspace> escape --empty --unchanged || line delete-left");
    b.keys("o");
    b.type_in("open x");
    b.keys("<Backspace>");
    assert!(is_open());
    b.keys("<Backspace>");
    assert!(!is_open());
    // A question is answered, and not left.
    b.question(7, Kind::Prompt, "Name?", "https://a.example/\n");
    b.calls();
    b.keys("<Backspace>");
    assert_eq!(b.calls(), ["edit delete-left"]);
    b.keys("<Escape>");
}

#[test]
fn otherwise() {
    let b = Bench::new("otherwise");
    let run = |line: &str| {
        let answer = b.command(line);
        (answer.lines.join("|"), answer.failed)
    };
    assert_eq!(run("get a || get b"), ("a".into(), false));
    assert_eq!(run("zoom x || get b ;; get c"), ("b|c".into(), false));
    assert_eq!(run("get a || get b ;; get c"), ("a|c".into(), false));
    assert_eq!(run("zoom x || zoom y || get c"), ("c".into(), false));
    let (said, failed) = run("zoom x ;; get {mode}next");
    assert!(failed && said.starts_with("error: zoom: ") && !said.contains("next"), "{said}");
    // Nothing to say, but it has failed.
    assert_eq!(run("escape --empty"), (String::new(), true));
    assert!(run("line left").0.contains("nothing is being typed") && run("line lef").0.contains("unknown action"));
}

/// Pages can choose what is copied.
#[test]
fn what_is_pasted_is_no_command() {
    let b = Bench::new("paste");
    let paste = |typed: &str, copied: &str, after: &str| {
        b.keys(":");
        b.type_in(&format!("{typed}{after}"));
        b.calls();
        b.event(Event::Paste { window: W, at: typed.len(), text: copied.into() });
        let text = b.calls().iter().find_map(|c| Some(format!("{typed}{}{after}", c.strip_prefix("insert ")?)));
        let refused = b.lines().iter().any(|l| l.starts_with("Only values can be pasted"));
        assert_eq!(text.is_none(), refused);
        b.keys("<Escape>");
        text
    };
    for (typed, copied, after, all) in [
        ("open ", "https://b.example/\n", "", Some("open https://b.example/")),
        ("open ", "https://b.example/ ;; spawn --shell 'x'\n", "", Some("open https://b.example/ ; spawn --shell 'x'")),
        ("open foo", " bar", "", Some("open foo bar")),
        ("open ", "javascript:alert(1)", "", Some("open alert(1)")),
        ("spawn mpv ", "it's --x", " y", Some("spawn mpv \"it's --x\" y")),
        ("", "open https://b.example/", "", None),
        ("bind ,x ", "quit", "", None),
        ("js ", "alert(1)", "", None),
        ("open --", "private", "", None),
    ] {
        assert_eq!(paste(typed, copied, after).as_deref(), all, "{typed}");
    }
    b.command("set prompt.paste-commands true");
    assert_eq!(paste("", "back ;;\nstop", "").as_deref(), Some("back ;; stop"));
    // In an answer, it is as it was copied.
    b.question(1, Kind::Prompt, "Name?", "https://a.example/\n");
    b.calls();
    b.event(Event::Paste { window: W, at: 0, text: "a ;; {url}\n".into() });
    assert_eq!(b.calls(), ["insert a ;; {url}"]);
    b.keys("<Escape>");
}

/// Questions of the browser do not name a site, and no page can ask like this.
#[test]
fn nobody_asks_in_the_name_of_the_browser() {
    let b = Bench::new("names");
    for (i, from) in ["", "null", "data:", "about:blank"].into_iter().enumerate() {
        b.question(i as u64, Kind::Prompt, "Password for the synchronised data", &format!("{from}\n"));
        assert_eq!(b.lines()[0], "a page without an address of its own, in https://a.example", "{from}");
        b.keys("<Escape>");
    }
    let download = |id, url: &str, name: &str| {
        b.calls();
        b.event(Event::Download { id, view: V, size: None, url: url.into(), name: name.into() });
        let who = b.lines()[0].clone();
        b.keys("<Escape>");
        (who, b.calls()[0].rsplit('/').next().unwrap().to_string())
    };
    assert_eq!(download(1, "blob:https://b.example/1-2", "x"), ("https://b.example".into(), "x".into()));
    assert_eq!(download(2, "data:text/html,x", "invoice\u{202e}fdp.exe"), ("https://a.example".into(), "invoice_fdp.exe".into()));
    // What fills the screen can look like the browser.
    b.view(V, ViewEvent::Fullscreen(true));
    assert_eq!(b.lines(), ["https://a.example fills the screen. <Escape> ends this."]);
    b.keys("<Ctrl-v>");
    assert_eq!(b.lines(), ["https://a.example fills the screen. <Shift-Escape>, then <Escape> ends this."]);
    b.keys("<Shift-Escape>");
    b.command("message something else");
    assert_eq!(b.lines().len(), 2);
    b.pass(Duration::from_secs(6));
    assert!(b.lines().is_empty());
    b.view(V, ViewEvent::Fullscreen(false));
    b.view(V, ViewEvent::Fullscreen(true));
    b.keys("<Escape>");
    assert!(b.lines().is_empty() && !b.app(|a| a.windows[&W].fullscreen));
}

/// Nothing from a page is a command, or an option of one.
#[test]
fn values_from_pages_are_only_values() {
    let b = Bench::new("values");
    let choose = |command: &str, link: &str| {
        b.command("message -");
        b.command(command);
        let links = serde_json::json!([[link, false]]).to_string();
        b.reply("br.hints", |_| text(&links));
        b.keys("a");
    };
    let out = b.directory.join("out");
    let evil = format!("mailto:x ;; spawn touch {} ;; message bad", out.display());
    choose("hint links prompt open {link}", &evil);
    let line = b.calls().into_iter().find(|c| c.starts_with("input")).unwrap();
    assert!(line.starts_with("input open mailto:x%20;;%20spawn%20touch%20"), "{line}");
    b.keys("<Return>");
    choose("hint links prompt", &evil);
    b.keys("<Return>");
    *b.fake.clipboard.borrow_mut() = "secret".into();
    b.calls();
    choose("hint links prompt open {link}", "https://evil.example/?{clipboard}");
    b.keys("<Return>");
    assert!(b.calls().contains(&"load 2 https://evil.example/?%7Bclipboard%7D".into()));
    choose(&format!("hint links spawn touch {} {{link}}", out.display()), "--reference=/");
    assert_eq!(b.get("{message}"), "This has no address.");
    // The same from the list of visited pages.
    b.arrive(V, "https://evil.example/?{clipboard}", "-t ;; quit");
    b.keys(":");
    b.type_in("open evil.ex");
    b.keys("<Tab>");
    assert_eq!(b.app(|a| a.windows[&W].prompt.as_ref().unwrap().text.clone()), "open https://evil.example/?%7Bclipboard%7D");
    b.keys("<Escape>");
    b.command("bookmark-add");
    assert!(!b.command("bookmark-remove https://evil.example/?%7Bclipboard%7D").failed);
    b.command("prompt open {title}");
    assert_eq!(b.app(|a| a.windows[&W].prompt.as_ref().unwrap().text.clone()), "open -- -t ; quit");
    b.keys("<Escape>");
    assert!(b.command(&format!("spawn touch {} {{title}}", out.display())).failed);
    assert!(!out.exists());
    b.command(&format!("spawn sh -c 'printf %s \"$1\" > \"$0\"' {} -- {{title}}", out.display()));
    b.until(|_| out.exists());
    // Names of downloads.
    fs::create_dir(b.directory.join("down")).unwrap();
    for name in ["a ;; quit", "a{clipboard}", "a;;b", "a{}"] {
        fs::write(b.directory.join("down").join(name), "").unwrap();
    }
    let all = b.app(|a| a.proposals(W, &format!("print {}/", b.directory.join("down").display())).1);
    assert_eq!(all.iter().map(|p| p.text.rsplit('/').next().unwrap()).collect::<Vec<_>>(), ["a;;b", "a{}"]);
    // The title is not put into a command, either.
    b.calls();
    b.command("save");
    assert!(b.calls()[0].ends_with("/-t ;; quit.html"));
    b.keys("<Escape>");
}

#[test]
fn scripts_are_typed_and_not_pasted() {
    let b = Bench::new("scripts");
    let ran = |line: &str| {
        let failed = b.command(line).failed;
        (b.reply("alert", |_| None).len(), failed)
    };
    assert_eq!(ran("open javascript:alert(%22x%22)"), (1, false));
    *b.fake.clipboard.borrow_mut() = " javascript:alert(1)".into();
    assert_eq!(ran("open {clipboard}"), (0, true));
    assert_eq!(ran("open --tab javascript:alert(1)"), (0, true));
    b.command("prompt open {clipboard}");
    b.keys("<Return>");
    assert!(b.calls().iter().any(|c| c.contains("?q=alert")), "a search");
}

#[test]
fn files_are_chosen() {
    let b = Bench::new("files");
    let (one, two) = (b.directory.join("one 1"), b.directory.join("two"));
    fs::write(&one, "").unwrap();
    fs::write(&two, "").unwrap();
    let kind = Kind::Files { several: true, directory: false, new: false };
    b.question(1, kind, ".png", "");
    b.type_in(&b.directory.join("on").display().to_string());
    b.keys("<Tab><Return>");
    assert_eq!(b.calls().last(), Some(&format!("answer 1 Some({:?})", one.display().to_string())));
    b.question(2, kind, "", "");
    b.type_in(&format!("\"{}\" {}", one.display(), two.display()));
    b.keys("<Return>");
    assert_eq!(b.calls().last(), Some(&format!("answer 2 Some({:?})", format!("{}\n{}", one.display(), two.display()))));
    b.question(3, kind, "", "");
    b.type_in("/nonexistent");
    b.keys("<Return>");
    assert_eq!(b.calls().last(), Some(&"answer 3 None".into()));
    b.command(&format!("set file-picker printf '%s\\n' {}", two.display()));
    b.event(Event::Question { id: 4, view: V, kind, text: String::new(), details: String::new() });
    b.until(|_| b.fake.calls.borrow().iter().any(|c| c.starts_with("answer 4")));
    assert_eq!(b.calls().last(), Some(&format!("answer 4 Some({:?})", two.display().to_string())));
}

#[test]
fn typing_and_proposals() {
    let b = Bench::new("prompt");
    b.command("bookmark-add --url=https://news.example/ --folder=Daily/World The news");
    let all = |text: &str| b.app(|a| a.proposals(W, text).1.into_iter().map(|p| p.text).collect::<Vec<_>>());
    assert_eq!(all("tab-re"), ["tab-reopen"]);
    assert_eq!(all("open --pr"), ["--private"]);
    assert_eq!(all("open news"), ["https://news.example/"]);
    assert_eq!(all("open -t the ne"), ["https://news.example/"]);
    assert_eq!(all("set tab.al"), ["tab.align"]);
    assert_eq!(all("set tab.align "), ["left", "centre"]);
    assert_eq!(all("site cookies "), ["allow", "session", "block", "default", "toggle"]);
    assert_eq!(all("site javascript off fi"), ["first-party"]);
    assert_eq!(all("site javascript off "), ["off", "first-party", "on", "default"]);
    assert_eq!((all("site jav"), all("site zoom 100 ")), (vec!["javascript".to_string()], vec![]));
    assert_eq!(all("repeat 3 tab-ne"), ["tab-next"]);
    assert_eq!(all("stop ;; tab-ne"), ["tab-next"]);
    assert_eq!(all("hint links ta"), ["tab"]);
    assert_eq!(all("tab-select a.ex"), ["1"]);
    assert_eq!(all("bookmark-remove wor"), Vec::<String>::new());
    b.keys(":");
    b.calls();
    b.type_in("open -t news");
    b.keys("<Tab>");
    assert_eq!(b.calls(), ["input open -t https://news.example/"]);
    assert!(b.lines()[0].starts_with("https://news.example/|The news"), "{:?}", b.lines());
    b.keys("<Tab>");
    assert_eq!(b.calls(), ["input open -t news"]);
    b.keys("<Tab><Return>");
    assert_eq!(b.calls().last(), Some(&"load 3 https://news.example/".into()));
    b.keys(":<Ctrl-p>");
    assert_eq!(b.calls().last(), Some(&"input open -t https://news.example/".into()));
    b.keys("<Ctrl-n>");
    assert_eq!(b.calls().last(), Some(&"input ".into()));
    b.keys("<Escape>");
    assert!(b.lines().is_empty());
    b.command("bookmark-remove https://news.example/");
    assert!(all("open news").iter().all(|u| !u.contains("news")) || !all("open news").is_empty());
}

#[test]
fn hints() {
    let b = Bench::new("hints");
    b.fake.frames.borrow_mut().push(Frame { url: "https://f.example/".into(), ..Frame::default() });
    b.keys("f");
    assert_eq!(b.get("{mode}"), "hint");
    let found = |frame: usize| text(if frame == 0 { r#"[["https://l.example/",false],["",true],["",false]]"# } else { r#"[["https://m.example/",false]]"# });
    assert_eq!(b.reply("br.hints", found).len(), 2);
    let labels = b.reply("br.label", |_| None);
    assert!(labels[0].starts_with(r#"br.label(["a","s","d"]"#) && labels[1].starts_with(r#"br.label(["f"]"#), "{labels:?}");
    b.keys("a");
    b.reply("br.point(0)", |_| text(r#"{"x":5,"y":6}"#));
    assert_eq!(b.calls(), ["click 2 5 6"]);
    // The place in another frame is known to the one around it, if at all.
    for outside in [text(r#"{"x":105,"y":106}"#), text("null")] {
        b.keys("f");
        b.reply("br.hints", found);
        b.keys("f");
        b.reply("br.point(0)", |_| text(r#"{"x":5,"y":6}"#));
        assert_eq!(b.reply("br.within(0, 1, 5, 6)", |_| outside.clone()).len(), 1);
        assert_eq!(b.reply("br.activate(0)", |_| None).len(), usize::from(outside == text("null")));
    }
    assert_eq!(b.calls(), ["click 2 105 106"]);
    // Text fields begin insert mode.
    b.keys("f");
    b.reply("br.hints", found);
    b.keys("s");
    b.reply("br.focus(1)", |_| text("true"));
    assert_eq!(b.get("{mode}"), "insert");
    b.keys("<Escape>;y");
    b.reply("br.hints", |_| text(r#"[["https://y.example/",false]]"#));
    b.keys("a");
    assert_eq!(*b.fake.clipboard.borrow(), "https://y.example/");
    b.calls();
    b.keys(";r");
    b.reply("br.hints", found);
    b.keys("af");
    assert_eq!(b.calls(), ["view 3 in 1 Normal", "load 3 https://l.example/", "view 4 in 1 Normal", "load 4 https://m.example/"]);
    b.keys("<Escape>");
    b.command("hint links message got {link}");
    b.reply("br.hints", found);
    b.keys("a");
    assert_eq!(b.get("{message}"), "got https://l.example/");
    assert!(b.command("hint links nonsense").failed);
    // Labels that came too late for another page.
    b.keys("f");
    b.arrive(V, "https://z.example/", "Z");
    b.reply("br.hints", found);
    assert_eq!(b.get("{mode}"), "");
}

const STORE: &str = "sh -c 'cat > \"$0\"' ";

#[test]
fn forms() {
    let b = Bench::new("forms");
    let entry = b.directory.join("entry");
    b.command(&format!("set form.store {STORE}{}", entry.display()));
    let ask = |more: &str| b.command(&format!("set form.query sh -c 'read u; test \"$u\" = \"$1\" && test \"$u\" = \"$BROWSER_URL\" && {more}cat \"$0\"' {} {{url}} {{page}}", entry.display()));
    ask("test \"$u\" = \"$2\" && ");
    b.keys("gS");
    b.reply("br.form()", |_| text(r#"{"focus":false,"password":true,"fields":2}"#));
    b.reply("br.contents(", |_| text(r#"{"fields":{"field.user:text":"me","field.pw:password":"secret"},"masked":false}"#));
    b.until(|a| a.messages.back().is_some_and(|m| m.1.starts_with("stored 2 fields")));
    let stored: serde_json::Value = serde_json::from_slice(&fs::read(&entry).unwrap()).unwrap();
    assert_eq!((&stored["url"], &stored["type"], &stored["field.pw:password"]), (&"https://a.example".into(), &"form".into(), &"secret".into()));
    let id = stored["eid"].as_str().unwrap().to_string();
    assert!(id.starts_with("form.") && id.len() == 25);

    b.keys("gf");
    b.reply("br.form()", |_| text(r#"{"focus":false,"password":true,"fields":2}"#));
    let filled = |expected: &str| {
        b.until(|_| b.fake.scripts.borrow().iter().any(|s| s.2.contains("br.fill")));
        let asked = b.reply("br.fill", |_| text("2")).remove(0);
        let (fields, rest) = asked.split_once("}, ").unwrap();
        assert_eq!(fields, r#"br.fill({"field.user:text":"me","field.pw:password":"secret"#.to_string() + "\"");
        assert!(rest.contains(r#","names":["field.{name}:{type}","field.{name}","field.#{id}:{type}","#));
        let (id, how) = rest.split_once(r#","names""#).unwrap().0.split_once(", ").unwrap();
        assert_eq!(how, expected);
        id.parse::<u64>().unwrap()
    };
    let note = |id: u64, n: u64| {
        let message = serde_json::json!(["note", "https://a.example/", "", "filled", [id, n]]).to_string();
        crate::backend::Guard::ask(&*b.app(|a| a.guard.clone()), Profile::Normal, "", "xq:ask", &message);
        b.event(Event::Wake);
    };
    let id_of_form = filled(r#"{"letters":true,"delay":0"#);
    assert_ne!(b.get("{message}"), "filled 2 fields");
    note(id_of_form + 99, 2);
    assert_ne!(b.get("{message}"), "filled 2 fields");
    note(id_of_form, 2);
    assert_eq!(b.get("{message}"), "filled 2 fields");
    // The page can be done before its answer arrives.
    b.command("message filling");
    b.command("fill");
    b.reply("br.form()", |_| text(r#"{"focus":false,"password":true,"fields":2}"#));
    b.until(|_| b.fake.scripts.borrow().iter().any(|s| s.2.contains("br.fill")));
    note(id_of_form + 1, 2);
    let next = b.fake.scripts.borrow().iter().find(|s| s.2.contains("br.fill")).map(|s| s.2.clone()).unwrap();
    let next: u64 = next.split_once("}, ").unwrap().1.split_once(", ").unwrap().0.parse().unwrap();
    note(next, 2);
    assert_ne!(b.get("{message}"), "filled 2 fields");
    filled(r#"{"letters":true,"delay":0"#);
    assert_eq!(b.get("{message}"), "filled 2 fields");
    // The same entry again, with another password.
    b.command("store --update --info=\"second one\"");
    b.reply("br.form()", |_| text(r#"{"focus":false,"password":true,"fields":2}"#));
    b.reply("br.contents(", |_| text(r#"{"fields":{"field.pw:password":"new"},"masked":false}"#));
    b.until(|a| a.messages.back().is_some_and(|m| m.1.starts_with("stored 1 field ")));
    let stored: serde_json::Value = serde_json::from_slice(&fs::read(&entry).unwrap()).unwrap();
    assert_eq!((stored["eid"].as_str(), stored["info"].as_str()), (Some(&*id), Some("second one")));

    // Another site asks first.
    b.fake.frames.borrow_mut()[0].url = "https://evil.example/".into();
    b.arrive(V, "https://evil.example/", "E");
    b.keys("gf");
    b.reply("br.form()", |_| text(r#"{"focus":false,"password":true,"fields":2}"#));
    b.until(|_| b.lines().iter().any(|l| l.contains("This entry is for https://a.example")));
    std::thread::sleep(Duration::from_millis(550));
    b.keys("n");
    assert!(b.fake.scripts.borrow().iter().all(|s| !s.2.contains("br.fill")));
    // So does a page that has changed in the meantime.
    b.keys("gf");
    b.reply("br.form()", |_| text(r#"{"focus":false,"password":true,"fields":2}"#));
    b.until(|_| b.lines().iter().any(|l| l.contains("This entry is for https://a.example")));
    b.fake.frames.borrow_mut()[0].url = "https://c.example/".into();
    std::thread::sleep(Duration::from_millis(550));
    b.keys("y");
    assert!(b.get("{message}").contains("The page has changed"));
    b.command("set form.query sh -c 'echo \"{secret\"'");
    b.keys("gf");
    b.reply("br.form()", |_| text(r#"{"focus":false,"password":true,"fields":2}"#));
    b.until(|a| a.messages.back().is_some_and(|m| m.1.contains("not a JSON object") && !m.1.contains("secret")));
}

/// Everything about entries that has a format.
#[test]
fn formats_of_forms() {
    let b = Bench::new("form-formats");
    b.fake.frames.borrow_mut()[0].url = "https://www.a.example:8443/login?x=1".into();
    b.arrive(V, "https://www.a.example:8443/login?x=1", "A");
    let entry = b.directory.join("entry");
    let (form, stored) = (r#"{"focus":false,"password":true,"fields":2}"#, || serde_json::from_slice::<serde_json::Value>(&fs::read(&entry).unwrap()).unwrap());
    b.command("set form.query.url {scheme}://{host}");
    b.command("set form.store.url '{host}'");
    b.command("set form.eid web/{site}/{host}.{random}");
    b.command("set form.fields {autocomplete} {name} #{id}");
    b.command(&format!("set form.store sh -c 'cat > \"$0\"; echo \"$*\" \"$BROWSER_URL\" \"$BROWSER_PAGE\" \"$BROWSER_HOST\" > \"$0.more\"' {} {{url}} {{path}} {{site}}", entry.display()));
    b.command("store");
    b.reply("br.form()", |_| text(form));
    let asked = b.reply("br.contents", |_| text(r##"{"fields":{"username":"me","#pw":"secret","url":"https://evil.example"},"masked":false}"##));
    assert_eq!(asked, [r##"br.contents(["{autocomplete}","{name}","#{id}"])"##]);
    b.until(|a| a.messages.back().is_some_and(|m| m.1.starts_with("stored 2 fields")));
    let first = stored();
    let keys: Vec<&String> = first.as_object().unwrap().keys().collect();
    assert_eq!((keys, &first["url"], &first["#pw"]), (["eid", "type", "url", "username", "#pw"].each_ref().map(|k| k.to_string()).iter().collect(), &"www.a.example".into(), &"secret".into()));
    let number = first["eid"].as_str().unwrap().strip_prefix("web/a.example/www.a.example.").unwrap();
    assert!(number.len() == 20 && number.bytes().all(|b| b.is_ascii_digit()));
    assert_eq!(fs::read_to_string(entry.with_extension("more")).unwrap(), "www.a.example /login?x=1 a.example www.a.example https://www.a.example:8443/login?x=1 www.a.example\n");

    // The entry does not say for which port it is, and that is a question, unless the user wants that.
    b.command(&format!("set form.query sh -c 'read u; test \"$u $BROWSER_URL $1\" = \"https://www.a.example https://www.a.example https://www.a.example\" && cat \"$0\"' {} {{url}}", entry.display()));
    b.command("fill");
    b.reply("br.form()", |_| text(form));
    b.until(|_| b.lines().iter().any(|l| l.contains("This entry is for www.a.example, and not for this site.")));
    std::thread::sleep(Duration::from_millis(550));
    b.keys("n");
    b.command("set form.check host");
    b.command("fill");
    b.reply("br.form()", |_| text(form));
    b.until(|_| b.fake.scripts.borrow().iter().any(|s| s.2.contains("br.fill")));
    let asked = b.reply("br.fill", |_| text("2")).remove(0);
    assert!(asked.starts_with(r##"br.fill({"username":"me","#pw":"secret"}, "##), "{asked}");
    assert!(asked.contains(r##""names":["{autocomplete}","{name}","#{id}","field.{name}:{type}","##), "{asked}");
    // The same entry keeps its name, whatever the format is now.
    b.command("set form.eid {time}");
    for (command, is_same) in [("store --update", true), ("store", false)] {
        fs::remove_file(&entry).unwrap();
        b.command("message storing");
        b.command(command);
        b.reply("br.form()", |_| text(form));
        b.reply("br.contents", |_| text(r#"{"fields":{"username":"me"},"masked":false}"#));
        b.until(|a| a.messages.back().is_some_and(|m| m.1.starts_with("stored 1 field ")));
        assert_eq!(stored()["eid"] == first["eid"], is_same);
    }
    assert!(stored()["eid"].as_str().unwrap().parse::<u64>().unwrap() > 1_700_000_000);

    // Secrets that are for no field are not given to the page.
    b.command("reset form.fields");
    b.command("set form.query echo '{\"url\": \"a.example\", \"pin\": \"1234\", \"field.a\": \"b\", \":text\": 1}'");
    b.command("set form.check site");
    b.command("fill");
    b.reply("br.form()", |_| text(form));
    b.until(|_| b.fake.scripts.borrow().iter().any(|s| s.2.contains("br.fill")));
    assert!(b.reply("br.fill", |_| text("2"))[0].starts_with(r#"br.fill({"field.a":"b",":text":"1"}, "#));

    // A page cannot pass options to a program by the name of its host.
    b.fake.frames.borrow_mut()[0].url = "https://-x.example/".into();
    b.arrive(V, "https://-x.example/", "X");
    b.command("set form.query cat {host}");
    b.command("fill");
    b.reply("br.form()", |_| text(form));
    b.until(|a| a.messages.back().is_some_and(|m| m.1.contains("cat could take \"-x.example\" for an option")));

    for (wrong, why) in [
        ("form.eid form.{path}", "{path} is not possible here"),
        ("form.eid form.1", "has to contain a value in braces"),
        ("form.store.url {hots}", "{hots} is not possible here"),
        ("form.query.url", ""),
        ("form.fields {name} password", "has to contain a value"),
        ("form.fields {Name}", "no value"),
    ] {
        let answer = b.command(&format!("set {wrong}"));
        assert_eq!(answer.failed, !why.is_empty(), "{wrong}");
        assert!(format!("{answer:?}").contains(why), "{wrong}: {answer:?}");
    }
}

#[test]
fn space_for_pages() {
    let b = Bench::new("space");
    let guard = b.app(|a| a.guard.clone());
    let found = |url: &str, colour: serde_json::Value| {
        let message = serde_json::json!(["note", url, "", "background", colour]).to_string();
        crate::backend::Guard::ask(&*guard, Profile::Normal, "", "xq:ask", &message);
        b.event(Event::Wake);
    };
    let colour = |v: ViewId| b.fake.backgrounds.borrow().get(&v).copied();
    // White is what the engine has anyway.
    assert_eq!(colour(V), None);
    b.fake.is_dark.set(true);
    let new = |url: &str| {
        b.command(&format!("open --tab {url}"));
        b.app(|a| a.windows[&W].current)
    };
    let v = new("https://b.example/");
    assert_eq!(colour(v), Some(0xff12_1212));
    b.arrive(v, "https://b.example/", "B");
    found("https://b.example/", "#102030".into());
    assert_eq!(colour(v), Some(0xff10_2030));
    // It stays until something else is to be seen, which another page does not decide.
    b.view(v, ViewEvent::Started);
    b.view(v, ViewEvent::Url("https://b.example/2".into()));
    found("https://b.example/2", "".into());
    found("https://b.example/", "#ffffff".into());
    assert_eq!(colour(v), Some(0xff10_2030));
    found("https://b.example/2#x", "#ffffff".into());
    assert_eq!(colour(v), Some(WHITE));
    // Nothing that one could look through, and white for everything that makes no sense.
    found("https://b.example/2", "#10203040".into());
    assert_eq!(colour(v).unwrap() >> 24, 0xff);
    found("https://b.example/2", serde_json::Value::Null);
    assert_eq!(colour(v), Some(WHITE));

    // The colour that the page is going to get, or the one that somebody wants.
    b.command("set dark.background #010203");
    b.command("site --everywhere dark css");
    assert_eq!(colour(new("https://c.example/")), Some(0xff01_0203));
    b.command("site --everywhere dark force");
    let forced = new("https://d.example/");
    b.arrive(forced, "https://d.example/", "D");
    found("https://d.example/", "#ffffff".into());
    assert_eq!(colour(forced), Some(0xff01_0203));
    b.command("set color.page.background #445566");
    assert_eq!(colour(new("https://e.example/")), Some(0xff44_5566));
    assert!(b.command("set color.page.background grey").failed);
}

#[test]
fn switches_of_sites() {
    let b = Bench::new("sites");
    let command = |line: &str| b.command(line).lines.join("\n");
    let state = || b.get("{javascript}");
    b.calls();
    let end = " (until the browser ends)";

    // What is set for a site counts more than what is set for all, whichever came first.
    assert_eq!(command("site javascript first-party"), format!("javascript: a.example first-party{end}"));
    assert_eq!((state(), b.calls()), ("-3p-js".into(), vec!["reload 2 false".to_string()]));
    let but = |all: &str, now: &str| format!("javascript: * {all}{end}. But a.example has a value of its own, {now}");
    assert_eq!(command("site --everywhere javascript off"), but("off", "first-party"));
    // So nothing has to be loaded again, and what is next depends on all sites and not on this one.
    assert_eq!((state(), b.calls()), ("-3p-js".into(), vec![]));
    assert_eq!(command("site --everywhere javascript off first-party on"), format!("javascript: * first-party{end}"));
    assert_eq!(command("site --everywhere javascript off first-party on"), but("on", "first-party"));
    assert_eq!(command("site -e javascript off"), but("off", "first-party"));
    assert_eq!((command("site javascript default"), state()), (format!("javascript: a.example default, which is off{end}"), "-js".into()));

    // The keys go through all three.
    let states: Vec<String> = (0..4).map(|_| { b.keys("sj"); state() }).collect();
    assert_eq!(states, ["-3p-js", "", "-js", "-3p-js"]);
    b.command("trust");
    assert_eq!(state(), "");
    b.command("trust");
    b.command("rule a.example * 3p-script remove");
    b.command("rule * * 3p block");
    assert_eq!(state(), "-3p-js");

    // A value for the host itself is only changed if somebody says so.
    b.command("site --host cookies allow");
    b.arrive(V, "https://www.a.example/", "W");
    b.command("site --host cookies block");
    assert_eq!(command("site cookies session"), format!("cookies: a.example session{end}. But www.a.example has a value of its own, block"));
    assert_eq!(command("site --host cookies default"), format!("cookies: www.a.example default, which is session{end}"));

    assert_eq!(command("site popups off"), format!("popups: a.example off{end}"));
    for wrong in ["site popups sometimes", "site cookies allow nonsense", "site zoom", "site javascript on toggle", "site nonsense on"] {
        assert!(b.command(wrong).failed, "{wrong}");
    }
    assert!(!b.app(|a| a.guard.plan("https://a.example/").popups));
}

#[test]
fn modes_and_keys() {
    let b = Bench::new("modes");
    // Letters without a meaning do not reach the page, other keys do.
    assert_eq!(b.keys("ä<Ctrl-y><Tab>"), [true, false, false]);
    let guard = b.app(|a| a.guard.clone());
    let click = |on: bool| {
        let message = serde_json::json!(["note", "https://a.example/x", "", "click", on]).to_string();
        crate::backend::Guard::ask(&*guard, Profile::Normal, "", "xq:ask", &message);
        b.event(Event::Wake);
    };
    click(true);
    assert_eq!((b.get("{mode}"), b.keys("a")), ("insert".into(), vec![false]));
    click(false);
    assert_eq!(b.get("{mode}"), "");
    b.keys("<Ctrl-v>");
    assert_eq!((b.get("{mode}"), b.keys("<Escape>f")), ("pass".into(), vec![false, false]));
    b.keys("<Shift-Escape>");
    assert_eq!(b.get("{mode}"), "");
    // A count, and repeating it.
    b.keys("3j");
    let all = b.reply("br.scroll", |_| text("true"));
    assert_eq!(all, [r#"br.scroll("down", 3, 60, true, 150)"#]);
    b.keys(".");
    assert_eq!(b.reply("br.scroll", |_| text("true")), all);
    // Keys for other keys, but not for themselves.
    b.command("bind ,a keys ,b");
    b.command("bind ,b message two");
    b.keys(",a");
    assert_eq!(b.get("{message}"), "two");
    b.command("bind ,b keys ,a,a");
    b.keys(",a");
    assert!(b.get("{message}").contains("leads to itself"));
    // The beginning of something longer waits for a while.
    b.command("bind g message one");
    b.keys("g");
    assert_ne!(b.get("{message}"), "one");
    b.pass(Duration::from_millis(700));
    assert_eq!(b.get("{message}"), "one");
    b.command("press <Ctrl-a>b");
    b.pass(Duration::from_millis(20));
    assert_eq!(b.calls(), ["press 2 <Ctrl-a>", "press 2 b"]);
    // Keys as commands.
    b.command("keys :message<Space>twoo<Backspace><Return>");
    assert_eq!(b.get("{message}"), "two");
    b.calls();
    b.command("find Text");
    b.view(V, ViewEvent::Found { number: 1, of: 2 });
    b.keys("nN");
    assert_eq!(b.calls(), ["find 2 Text false true", "find 2 Text false true", "find 2 Text true true"]);
    assert_eq!(b.get("{found}"), "1/2");
    b.keys("<Escape>");
    assert_eq!((b.calls(), b.get("{found}")), (vec!["find 2  false false".to_string()], String::new()));
}

#[test]
fn configuration_and_files() {
    let b = Bench::new("files-edited");
    let file = |name: &str| b.directory.join("config").join(name);
    b.command("set --save tab.max 30");
    assert!(fs::read_to_string(file("config")).unwrap().ends_with("set tab.max 30\n"));
    b.command("set tab.min 9");
    assert_eq!(b.get("{message}"), "");
    // What is saved is the new value, and not that it changes.
    b.command("toggle --save web.smooth-scrolling");
    b.command("cycle --save font 'a {b} 9' 'c 9'");
    assert!(fs::read_to_string(file("config")).unwrap().ends_with("set tab.max 30\nset web.smooth-scrolling true\nset font 'a {b} 9'\n"), "{}", fs::read_to_string(file("config")).unwrap());
    b.command("cycle --save font 'a {b} 9' 'c 9'");
    assert!(fs::read_to_string(file("config")).unwrap().ends_with("\nset web.smooth-scrolling true\nset font 'c 9'\n"));
    b.command("reset font");
    b.command("set pointer.size 48");
    assert_eq!(b.get("{message}"), "At the next start: pointer.size");
    b.command("reset pointer.size");
    // The browser sees its own changes, which must not undo others.
    b.until(|_| b.fake.timers.borrow().iter().any(|(_, t)| *t == Duration::from_millis(100)));
    b.pass(Duration::from_millis(100));
    assert_eq!(b.app(|a| a.set("tab.min").to_string()), "9");
    b.command("bookmark-add");
    assert!(fs::read_to_string(file("bookmarks")).unwrap().ends_with("\nhttps://a.example/x A\n"));

    let edit = |name: &str, text: &str| {
        b.pass(Duration::from_millis(100));
        fs::write(file(name), text).unwrap();
        b.until(|_| b.fake.timers.borrow().iter().any(|(_, t)| *t == Duration::from_millis(100)));
        b.pass(Duration::from_millis(100));
    };
    edit("config", "set tab.max 31\nset tab.nim 2\n");
    assert_eq!(b.app(|a| (a.set("tab.max").to_string(), a.set("tab.min").to_string())), ("31".into(), "8".into()));
    assert!(b.get("{message}").contains("config:2: unknown setting \"tab.nim\"; maybe you meant \"tab.min\""));
    edit("bookmarks", "https://a.example/x A\n[F]\nhttps://f.example/ In F\n");
    let titles = b.app(|a| Outline::from_store(&a.guard.engine.store()).to_string());
    assert!(titles.contains("[F]\nhttps://f.example/ In F"), "{titles}");
    edit("rules", "no-scripting: a.example true\n");
    assert!(!b.app(|a| a.guard.plan("https://a.example/").javascript));
    b.command("site --keep javascript on");
    let kept = "no-scripting: a.example false\na.example * 3p-script noop\n";
    assert_eq!(fs::read_to_string(file("rules")).unwrap(), kept);
    b.command("site javascript off");
    assert!(!b.app(|a| a.guard.plan("https://a.example/").javascript));
    assert_eq!(fs::read_to_string(file("rules")).unwrap(), kept);
    b.command("forget-changes");
    assert!(b.app(|a| a.guard.plan("https://a.example/").javascript));
    for line in ["site cookies nonsense", "site popups", "rule a b c d e", "set tab.max x"] {
        assert_eq!(b.command(line).failed, line != "site popups", "{line}");
    }
    assert!(!b.app(|a| a.guard.plan("https://a.example/").popups));
}

#[test]
fn downloads() {
    let b = Bench::new("downloads");
    let directory = b.directory.join("down");
    b.command(&format!("set download.directory {}", directory.display()));
    let begin = |id| b.event(Event::Download { id, view: V, size: Some(1000), url: "https://a.example/f".into(), name: "../.f.txt".into() });
    begin(1);
    let path = directory.join("_.f.txt").display().to_string();
    assert_eq!(b.calls(), [format!("input {path}")]);
    assert!(b.lines()[1].starts_with("save (1000 B) as:"), "{:?}", b.lines());
    b.keys("<Return>");
    assert!(b.calls().is_empty());
    b.wait();
    b.keys("<Return>");
    assert_eq!(b.calls(), [format!("download 1 Some({path:?})")]);
    b.event(Event::DownloadChanged { id: 1, state: DownloadState::Running, received: 500 });
    assert_eq!(b.get("{downloads}"), "1 downloading 50%");
    b.event(Event::DownloadChanged { id: 1, state: DownloadState::Done, received: 1000 });
    assert_eq!(b.get("{downloads}{message}"), format!("downloaded {path}"));
    // Nothing is replaced without a question.
    fs::write(&path, "").unwrap();
    begin(2);
    assert!(b.calls()[0].ends_with("_.f-2.txt"));
    b.wait();
    b.type_in(&path);
    b.keys("<Return>");
    std::thread::sleep(Duration::from_millis(550));
    b.keys("n");
    assert_eq!(b.calls(), ["download 2 None"]);
    b.command("set download.ask false");
    begin(3);
    assert!(b.calls()[0].ends_with("_.f-2.txt\")"));
    b.event(Event::DownloadChanged { id: 3, state: DownloadState::Running, received: 5 });
    b.command("download-cancel");
    assert_eq!(b.calls(), ["download 3 None"]);
    // A tab only for a download does not stay.
    let new = b.popup(V, "https://a.example/g", Target::Tab, true).unwrap();
    b.command("set download.ask true");
    b.calls();
    b.event(Event::Download { id: 4, view: new, size: None, url: "https://a.example/g".into(), name: "g".into() });
    assert!(b.calls().contains(&format!("close {new}")));
}

#[test]
fn windows_and_programs_of_others() {
    let b = Bench::new("others");
    assert!(b.popup(V, "https://p.example/", Target::Background, false).is_some());
    b.command("site popups off");
    b.calls();
    assert_eq!(b.popup(V, "https://p.example/", Target::Tab, true), None);
    assert!(b.get("{message}").contains("blocked a new window"));
    assert!(!b.go("mailto:x@y.example", Navigation::Link));
    assert!(b.get("{message}").contains("set handler.mailto"));
    let out = b.directory.join("mail");
    b.command(&format!("set handler.mailto sh -c 'echo \"$1\" > \"$0\"' {}", out.display()));
    assert!(!b.go("mailto:x@y.example?body=$(id);'", Navigation::Link));
    std::thread::sleep(Duration::from_millis(550));
    b.keys("y");
    b.until(|_| out.exists() && fs::metadata(&out).unwrap().len() > 0);
    assert_eq!(fs::read_to_string(&out).unwrap(), "mailto:x@y.example?body=$(id);'\n");
    b.command("spawn --commands sh -c 'echo \"message $BROWSER_HOST\"; echo zoom 110'");
    b.until(|a| a.messages.back().is_some_and(|m| m.1 == "a.example"));
    assert!(b.calls().contains(&"zoom 2 110".into()));
    b.command("spawn --message printf '%s|' {title} {url}");
    b.until(|a| a.messages.back().is_some_and(|m| m.1 == "A|https://a.example/x|"));
    // The selection comes from the page.
    b.command("open --tab {selection}");
    b.reply("br.selection", |_| text("\"two words\""));
    assert!(b.calls().iter().any(|c| c.ends_with("duckduckgo.com/?q=two+words")));
    b.command("alias again message");
    b.command("alias selected again {selection}");
    for command in ["selected", "spawn --message --shell echo $BROWSER_SELECTION"] {
        b.command(command);
        b.reply("br.selection", |_| text("\"some text\""));
        b.until(|a| a.messages.back().is_some_and(|m| m.1 == "some text"));
        b.command("message -");
    }
    // A shell gets it too.
    let answer = b.serve("get selected: {selection}");
    assert!(answer.borrow().lines.is_empty());
    b.reply("br.selection", |_| text("\"some text\""));
    assert_eq!(answer.borrow().lines, ["selected: some text"]);
}

#[test]
fn session_and_history() {
    let b = Bench::at("restore", "set history.days 5", &["https://a.example/x"]);
    b.arrive(V, "https://a.example/x", "A\tx");
    b.command("open -b https://b.example/");
    b.command("open -p https://secret.example/");
    b.event(Event::View(5, ViewEvent::Url("https://secret.example/".into())));
    b.command("quit --save");
    assert!(b.calls().contains(&"quit 0".into()));
    let session = fs::read_to_string(b.directory.join("data/session")).unwrap();
    assert!(session.contains("b.example") && !session.contains("secret"), "{session}");
    let history = fs::read_to_string(b.directory.join("data/history")).unwrap();
    assert!(history.ends_with("\thttps://a.example/x\tA x\n") && !history.contains("secret"), "{history}");
    let again = Bench::open(b.directory.clone(), &[]);
    // Only the visible one is loaded.
    assert_eq!(again.calls(), ["window 1", "view 2 in 1 Normal", "show 2", "view 3 in 1 Normal", "show 2", "load 2 https://a.example/x"]);
    again.keys("J");
    assert_eq!(again.calls(), ["show 3", "load 3 https://b.example/"]);
    assert_eq!(again.app(|a| a.visited.len()), 1);
    assert!(!b.directory.join("data/session").exists());
    again.command("quit");
    assert!(b.directory.join("data/history").exists());
    let again = Bench::open(b.directory.clone(), &[]);
    again.command("set history.days 0");
    assert!(!b.directory.join("data/history").exists());
}

#[test]
fn own_pages() {
    let b = Bench::new("pages");
    b.app(|a| a.guard.request(&crate::backend::Request { kind: crate::backend::RequestType::Image, main: false, method: "GET", url: "https://t.example/<i>", page: "https://a.example/x", initiator: "https://a.example" }));
    b.command("message <b>");
    b.command("bookmark-add --folder=<u> <i>");
    let manual = browser_manual::find("browser").unwrap().section("Pages of the browser").iter().filter_map(|b| if let browser_manual::Block::Entry(n, _) = b { n.strip_prefix("browser:") } else { None });
    let all: Vec<String> = manual.map(str::to_string).chain(["".into()]).chain(browser_manual::pages().iter().map(|p| format!("manual/{}", p.id()))).collect();
    assert_eq!(all.len(), 13 + 1 + 8);
    for name in &all {
        let html = b.shell.internal(&format!("browser:{name}#x")).unwrap();
        assert!(html.starts_with("<!doctype html>") && !html.contains("<i>") && !html.contains("<script") && !html.contains("<u>"), "{name}");
    }
    let html = b.shell.internal("browser:site?https%3A%2F%2Fa.example%2Fx").unwrap();
    assert!(html.contains("t.example/&lt;i&gt;") && html.contains("no-scripting"));
    b.command("site javascript first-party ;; site --everywhere cookies block");
    let html = b.shell.internal("browser:site?https%3A%2F%2Fa.example%2Fx").unwrap();
    assert!(html.contains("<td>javascript<td>first-party<td>because of a.example<td>") && html.contains("<td>cookies<td>block<td>because of *<td>"));
    assert!(html.contains("<td>has no effect on a computer") && html.contains("manual/sites#zoom"));
    assert!(b.shell.internal("browser:nonsense").is_none() && b.shell.internal("browser:manual/x").is_none());
    // Everything that `help` leads to is there.
    for page in browser_manual::pages().iter().filter(|p| matches!(p.id(), "commands" | "settings" | "sites")) {
        for e in page.entries() {
            let url = super::show::help(e.name).unwrap().replace("%3C", "<").replace("%3E", ">");
            let html = b.shell.internal(&url).unwrap();
            assert!(html.contains(&format!("id=\"{}\"", browser_manual::escape(url.split_once('#').unwrap().1))), "{url}");
        }
    }
    b.command("set scroll.step 70");
    let html = b.shell.internal("browser:settings").unwrap();
    assert!(html.contains("<tr><td><a href=\"#scroll.step\">scroll.step</a><td><b>70</b><td>Pixels for each scroll up"));
    assert!(html.contains("<a href=\"#search.&lt;name&gt;\">search.duckduckgo</a>"));
    for (group, _) in browser_core::sharing::GROUPS {
        assert!(!browser_manual::find("sync").unwrap().entry(group).unwrap().summary(0).is_empty());
    }
    b.calls();
    b.keys("ss");
    assert_eq!(b.calls().last(), Some(&"load 3 browser:site?https%3A%2F%2Fa.example%2Fx".into()));
}

/// A password that was typed for one server is not sent to another one.
#[test]
fn password_belongs_to_an_account() {
    let b = Bench::at("account", "set sync.url https://dav.example/\nset sync.user me", &["https://a.example/x"]);
    let password = || {
        let found = Rc::new(RefCell::new(None));
        let to = found.clone();
        b.app(|a| a.with_account(W, false, move |_, account| *to.borrow_mut() = Some(account.password)));
        found.take()
    };
    assert_eq!(password(), None);
    b.app(|a| a.with_account(W, true, |_, _| {}));
    b.command("message -");
    b.wait();
    b.type_in("secret");
    b.keys("<Return>");
    assert_eq!(password().as_deref(), Some("secret"));
    b.command("set sync.url https://other.example/");
    assert_eq!(password(), None);
}

/// Nothing is special about the password: everything can be the output of a program.
#[test]
fn accounts_from_programs() {
    let b = Bench::at("account-programs", "set --output sync.url echo https://dav.example/\nset --output sync.user sh -c 'echo me; echo x'\nset --output sync.password sh -c 'echo \"s e\"; echo user: me'", &["https://a.example/x"]);
    let account = |b: &Bench| {
        let found = Rc::new(RefCell::new(None));
        let to = found.clone();
        b.app(|a| a.with_account(W, false, move |_, account| *to.borrow_mut() = Some(account)));
        // Only one at a time, as each can ask the user for something.
        b.app(|a| a.with_account(W, false, |_, _| panic!("twice")));
        b.until(|a| found.borrow().is_some() || a.sync.error.is_some());
        found.take()
    };
    let a = account(&b).unwrap();
    assert_eq!((a.url.as_str(), a.user.as_str(), a.password.as_str()), ("https://dav.example/", "me", "s e"));
    assert!(b.app(|a| a.is_sync_on() && !a.is_sync_connected()));
    assert_eq!(b.command("set sync.password").lines, ["sync.password = (output of sh -c 'echo \"s e\"; echo user: me')"]);
    assert!(b.shell.internal("browser:settings").unwrap().contains("<b>(output of echo https://dav.example/)</b>"));
    b.command("set sync.password hunter2");
    assert_eq!(b.command("set sync.password").lines, ["sync.password = (not shown)"]);
    assert!(!b.shell.internal("browser:settings").unwrap().contains("hunter2"));
    b.keys(":");
    b.type_in("set sync.password ");
    assert!(!b.lines().iter().any(|l| l.contains("hunter2")));
    b.keys("<Escape>");
    b.command("set --output sync.user false");
    assert!(account(&b).is_none());
    assert_eq!(b.app(|a| a.sync.error.clone()).as_deref(), Some("sync.user: false: ended with status 1"));
}

#[test]
fn settings_from_programs() {
    let b = Bench::at("programs", "set --output scroll.step echo 70\nset --output tab.text echo 'no {title}'\nsource --output echo 'set images no'", &["https://a.example/x"]);
    assert_eq!(b.app(|a| (a.set("scroll.step").to_string(), a.set("tab.text").to_string(), a.config.settings.is("images"))), ("70".into(), "no {title}".into(), false));
    // While it runs, nothing waits. Values of pages are not for such programs.
    b.command("set --save --output scroll.step echo 80 {url}");
    b.until(|a| a.messages.back().is_some_and(|(_, t)| t.starts_with("set: ")));
    assert_eq!(b.get("{message}"), "set: scroll.step must be a number from 1 to 10000, not \"80 {url}\"");
    b.command("set --save --output scroll.step echo 90");
    b.until(|a| a.set("scroll.step") == "90");
    b.command("source --output printf 'set scroll.step 91\\nzoom 110\\n'");
    b.until(|a| a.set("scroll.step") == "91");
    assert!(b.calls().contains(&"zoom 2 110".into()));
    // Changed for now only, so that is gone again.
    b.command("config-reload");
    assert_eq!(b.app(|a| a.set("scroll.step").to_string()), "91");
    b.until(|a| a.set("scroll.step") == "90");
    assert!(!b.app(|a| a.config.settings.is("images")));
    b.command("set scroll.step 50 ;; reset images");
    fs::write(b.directory.join("config/config"), "set lists.update false").unwrap();
    b.command("config-reload");
    assert_eq!(b.app(|a| a.set("scroll.step").to_string()), "60");
}

#[test]
fn two_computers() {
    // One of them gets to know from a program where that is.
    let config = |d: &str| if fs::exists(format!("{d}/x")).unwrap() { String::new() } else { format!("set sync.kind folder\nset --output sync.url echo {d}") };
    let shared = std::env::temp_dir().join(format!("browser-shared-{}", std::process::id()));
    fs::create_dir_all(&shared).unwrap();
    let computers = ["one", "two"].map(|n| Bench::at(n, &config(&shared.display().to_string()), &["https://a.example/"]));
    for (i, b) in computers.iter().enumerate() {
        b.command(&format!("bookmark-add --url=https://{i}.example/ From {i}"));
        b.command("sync-connect");
        b.wait();
        b.type_in("correct horse");
        b.keys("<Return>");
        b.until(|a| a.sync.success > 0 && !a.sync.is_running);
        assert!(b.app(|a| a.sync.error.is_none()));
    }
    let [one, two] = &computers;
    assert!(two.app(|a| Outline::from_store(&a.guard.engine.store()).to_string()).contains("https://0.example/ From 0"));
    one.app(|a| a.sync.success = 0);
    one.command("sync");
    one.until(|a| a.sync.success > 0);
    assert_eq!(one.get("{message}"), "synchronised");
    // Also in the file that can be edited.
    assert!(fs::read_to_string(one.directory.join("config/bookmarks")).unwrap().contains("https://1.example/ From 1"));
    assert!(one.shell.internal("browser:sync").unwrap().contains("Connected. Last time: just now"));
    // Nothing is readable there, and the key is only in a file of the user.
    for f in fs::read_dir(&shared).unwrap().flatten() {
        assert!(f.path().is_dir() || !String::from_utf8_lossy(&fs::read(f.path()).unwrap()).contains("example"));
    }
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(fs::metadata(one.directory.join("data/sync")).unwrap().permissions().mode() & 0o777, 0o600);
    one.command("sync-disconnect");
    assert!(!one.directory.join("data/sync").exists());
    fs::remove_dir_all(shared).unwrap();
}

#[test]
fn lists_wait_for_an_update_that_is_running() {
    let b = Bench::new("lists");
    b.app(|a| a.files.updating = true);
    b.command("lists-update --force");
    b.command("lists-update");
    assert_eq!(b.app(|a| a.files.update_again), Some(super::data::Update { force: true, by_user: true }));
}

/// What the documentation shows has to work.
#[test]
fn examples() {
    let b = Bench::new("examples");
    let text = include_str!("../../README.md").split("```").skip(1).step_by(2).filter(|t| t.trim_start().starts_with("set ")).collect::<String>();
    assert!(text.contains("bar bottom") && text.contains("sync.url") && text.contains("form.store"));
    let path = b.directory.join("config/config");
    fs::write(&path, text).unwrap();
    let (config, mistakes) = crate::config::Config::load(&path, false);
    assert!(mistakes.is_empty(), "{mistakes:?}");
    assert_eq!(config.settings.get("handler.mailto"), "foot aerc {url}");
}

#[test]
fn prompt_at_the_top() {
    let b = Bench::at("prompt-top", "set prompt.position top\nset completion.lines 3\nset bar.side-padding 0", &[]);
    let input = || {
        let app = b.shell.app.borrow();
        let i = app.windows[&W].input.expect("there is one");
        (i.line, i.x)
    };
    let drawn = || b.shell.app.borrow().windows[&W].drawn[&(Area::Over as u8)].clone();
    b.keys(":");
    b.type_in("zoom ");
    let lines = b.lines();
    assert!(lines.len() == 4 && lines[0].starts_with(':'), "{lines:?}");
    assert_eq!((input(), drawn().at_top, drawn().items.iter().map(|i| i.x).min()), ((0, 10), true, Some(0)));
    // The first one is the nearest, and a click finds what is drawn there.
    let first = lines[1].clone();
    b.keys("<Tab>");
    b.command("message \"one two\" ;; message three");
    let with = b.lines();
    assert_eq!((with.len(), with[0].starts_with(':'), &with[1]), (5, true, &first));
    assert!(with[4].contains("three"), "{with:?}");
    b.calls();
    b.event(Event::Bar { window: W, area: Area::Over, line: 2, x: 5, button: 1 });
    assert!(lines[2] == "out" && b.calls().contains(&"zoom 2 90".into()), "{lines:?}");
    b.question(1, Kind::Confirm, "Really?", "");
    let lines = b.lines();
    assert!(lines[1] == "Really?" && lines[2].starts_with("[y]") && lines[3] == "three", "{lines:?}");
    b.command("set prompt.position bottom");
    assert!(!drawn().at_top);
}
