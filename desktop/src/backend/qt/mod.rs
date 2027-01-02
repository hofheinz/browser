//! QtWebEngine and Qt Widgets. `shim.cpp` translates to C++, this file to C; see `shim.h`.

use super::*;
use crate::keys::{Key, Name};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::OnceLock;

#[repr(C)]
#[derive(Clone, Copy)]
struct Text {
    at: *const u8,
    size: usize,
}

impl Text {
    fn new(s: &str) -> Self {
        Self { at: s.as_ptr(), size: s.len() }
    }

    fn get(&self) -> String {
        if self.size == 0 {
            return String::new();
        }
        // SAFETY: the other side passes as many valid bytes as it says, for the time of the call.
        let bytes = unsafe { std::slice::from_raw_parts(self.at, self.size) };
        String::from_utf8_lossy(bytes).into_owned()
    }
}

type Sink = extern "C" fn(*mut c_void, Text);

#[repr(C)]
struct RawRequest {
    kind: i32,
    navigation: i32,
    method: Text,
    url: Text,
    page: Text,
    initiator: Text,
}

#[repr(C)]
struct Callbacks {
    ready: extern "C" fn(),
    event: extern "C" fn(i32, u64, i64, i64, Text, Text),
    key: extern "C" fn(u32, i32, u32, Text) -> bool,
    request: extern "C" fn(*const RawRequest, *mut c_void, Sink) -> i32,
    cookie: extern "C" fn(u32, Text, Text, bool) -> bool,
    ask: extern "C" fn(u32, Text, Text, Text, *mut c_void, Sink),
    internal: extern "C" fn(Text, *mut c_void, Sink),
    navigate: extern "C" fn(u32, Text, i32, bool, bool) -> bool,
    open: extern "C" fn(u32, Text, i32, bool) -> u32,
}

#[repr(C)]
struct RawSetup {
    scheme: Text,
    storage: Text,
    cache: Text,
    user_agent: Text,
    languages: Text,
}

#[repr(C)]
struct RawItem {
    line: i32,
    x: i32,
    width: i32,
    text: Text,
    foreground: u32,
    background: u32,
    bold: u8,
    elide: u8,
    align: u8,
}

#[repr(C)]
struct RawScript {
    code: Text,
    world: u32,
}

unsafe extern "C" {
    fn br_run(name: Text, setup: *const RawSetup, callbacks: *const Callbacks) -> i32;
    safe fn br_quit(code: i32);
    safe fn br_wake();
    safe fn br_timer(id: u64, milliseconds: i32);
    fn br_versions(to: *mut c_void, sink: Sink);
    fn br_clipboard(primary: bool, to: *mut c_void, sink: Sink);
    fn br_set_clipboard(primary: bool, text: Text);
    fn br_attribute(name: Text, on: bool) -> bool;
    fn br_engine_font(which: Text, family: Text);
    fn br_engine_font_size(which: Text, pixels: i32);
    fn br_spelling(languages: Text);
    fn br_font(families: Text, points: f64, pixels: i32) -> i32;
    fn br_measure(text: Text, bold: bool) -> i32;
    safe fn br_is_dark() -> bool;
    safe fn br_window_open(window: u32, background: u32);
    safe fn br_window_close(window: u32);
    fn br_window_title(window: u32, title: Text);
    safe fn br_window_fullscreen(window: u32, on: bool);
    safe fn br_window_activate(window: u32);
    safe fn br_window_width(window: u32) -> i32;
    fn br_draw(window: u32, area: u8, lines: i32, height: i32, background: u32, at_top: bool, items: *const RawItem, count: usize);
    safe fn br_input_show(window: u32, area: u8, line: i32, x: i32, width: i32, secret: bool, foreground: u32, background: u32);
    fn br_input_set(window: u32, text: Text, cursor: i32, selected: i32);
    safe fn br_input_cursor(window: u32, shape: u8, width: i32, blink: i32, colour: u32);
    fn br_input_insert(window: u32, text: Text, to: *mut c_void, sink: Sink);
    safe fn br_input_at(window: u32) -> i64;
    fn br_input_edit(window: u32, action: Text, select: bool, spaces: bool, to: *mut c_void, sink: Sink) -> bool;
    safe fn br_input_hide(window: u32);
    fn br_scripts(profile: u32, scripts: *const RawScript, count: usize);
    safe fn br_view_open(view: u32, window: u32, profile: u32);
    safe fn br_view_move(view: u32, window: u32);
    safe fn br_view_close(view: u32);
    safe fn br_view_show(window: u32, view: u32);
    safe fn br_view_focus(view: u32);
    fn br_load(view: u32, url: Text);
    fn br_html(view: u32, html: Text, url: Text);
    safe fn br_go(view: u32, steps: i32);
    safe fn br_reload(view: u32, everything: bool);
    safe fn br_stop(view: u32);
    fn br_history(view: u32, to: *mut c_void, sink: Sink);
    safe fn br_page(view: u32, javascript: bool, images: bool, autoplay: bool, force_dark: bool);
    safe fn br_zoom(view: u32, factor: f64);
    safe fn br_background(view: u32, colour: u32);
    safe fn br_mute(view: u32, on: bool);
    safe fn br_frames(view: u32) -> usize;
    fn br_frame_url(view: u32, frame: usize, to: *mut c_void, sink: Sink);
    safe fn br_frame_place(view: u32, frame: usize, parent: bool) -> usize;
    fn br_script(view: u32, frame: usize, world: u32, code: Text, reply: u64);
    fn br_find(view: u32, text: Text, backward: bool, exact: bool);
    safe fn br_click(view: u32, x: f64, y: f64);
    safe fn br_hover(view: u32, x: f64, y: f64);
    fn br_press(view: u32, key: i32, modifiers: u32, text: Text);
    fn br_edit(view: u32, action: Text);
    fn br_save(view: u32, path: Text, format: i32);
    fn br_print(view: u32, path: Text);
    fn br_fetch(view: u32, url: Text, name: Text);
    safe fn br_inspect(view: u32, tools: u32);
    fn br_answer(question: u64, yes: bool, text: Text);
    fn br_download(download: u64, path: Text);
    fn br_cookies(profile: u32, to: *mut c_void, sink: Sink);
    fn br_cookie_delete(profile: u32, domain: Text, path: Text, name: Text);
    fn br_clear(profile: u32, origins: Text, id: u64);
    safe fn br_cookies_load(profile: u32, id: u64);
    safe fn br_clear_cache(profile: u32);
    safe fn br_clear_visited(profile: u32);
}

// In all blocks below, texts live as long as the calls that get them.

extern "C" fn append(to: *mut c_void, text: Text) {
    // SAFETY: only ever passed together with a pointer to a `String`, see `collect`.
    unsafe { &mut *to.cast::<String>() }.push_str(&text.get());
}

fn collect(f: impl FnOnce(*mut c_void, Sink)) -> String {
    let mut result = String::new();
    f((&raw mut result).cast(), append);
    result
}

fn give(to: *mut c_void, sink: Sink, text: &str) {
    sink(to, Text::new(text));
}

const OWN_WORLD: u32 = 11;

fn world(w: World) -> u32 {
    match w {
        World::Page => 0,
        World::Own => OWN_WORLD,
    }
}

fn profile(p: Profile) -> u32 {
    match p {
        Profile::Normal => 0,
        Profile::Private => 1,
    }
}

fn to_profile(p: u32) -> Profile {
    if p == 0 { Profile::Normal } else { Profile::Private }
}

// ---- Calls from Qt ----

type Start = Box<dyn FnOnce(Rc<dyn Backend>) -> Rc<dyn Handler>>;

thread_local! {
    static START: RefCell<Option<Start>> = const { RefCell::new(None) };
    static HANDLER: RefCell<Option<Rc<dyn Handler>>> = const { RefCell::new(None) };
    static PREFERS_DARK: Cell<Option<bool>> = const { Cell::new(None) };
}
static GUARD: OnceLock<Arc<dyn Guard>> = OnceLock::new();

fn handler() -> Option<Rc<dyn Handler>> {
    HANDLER.with_borrow(Clone::clone)
}

extern "C" fn on_ready() {
    if let Some(start) = START.take() {
        let handler = start(Rc::new(Qt { prefers_dark: PREFERS_DARK.get() }));
        HANDLER.set(Some(handler));
    }
}

extern "C" fn on_key(window: u32, key: i32, modifiers: u32, text: Text) -> bool {
    match (handler(), to_key(key, modifiers, &text.get())) {
        (Some(h), Some(k)) => h.key(window, &k, modifiers & 16 != 0),
        _ => false,
    }
}

extern "C" fn on_request(r: *const RawRequest, to: *mut c_void, sink: Sink) -> i32 {
    // SAFETY: valid during the call.
    let r = unsafe { &*r };
    let Some(guard) = GUARD.get() else { return 1 };
    let (method, url, page, initiator) = (r.method.get(), r.url.get(), r.page.get(), r.initiator.get());
    use RequestType::*;
    // `QWebEngineUrlRequestInfo::ResourceType`.
    let kind = match r.kind {
        0 | 19 => Document,
        1 | 20 => Frame,
        2 => Stylesheet,
        3 | 9 | 10 | 15 | 21 => Script,
        4 | 12 => Image,
        5 => Font,
        7 | 17 => Object,
        8 => Media,
        13 => Xhr,
        14 | 16 => Ping,
        254 => WebSocket,
        _ => Other,
    };
    let request = Request { kind, main: kind == Document, method: &method, url: &url, page: &page, initiator: &initiator };
    match guard.request(&request) {
        Verdict::Allow => 0,
        Verdict::Block => 1,
        Verdict::Instead(url) => {
            give(to, sink, &url);
            2
        }
    }
}

extern "C" fn on_cookie(p: u32, page: Text, origin: Text, third_party: bool) -> bool {
    GUARD.get().is_some_and(|g| g.cookie(to_profile(p), &page.get(), &origin.get(), third_party))
}

extern "C" fn on_ask(p: u32, initiator: Text, url: Text, message: Text, to: *mut c_void, sink: Sink) {
    if let Some(g) = GUARD.get() {
        let reply = g.ask(to_profile(p), &initiator.get(), &url.get(), &message.get());
        give(to, sink, &reply.mime);
        give(to, sink, "\n");
        sink(to, Text { at: reply.body.as_ptr(), size: reply.body.len() });
    }
}

extern "C" fn on_internal(url: Text, to: *mut c_void, sink: Sink) {
    if let Some(html) = handler().and_then(|h| h.internal(&url.get())) {
        give(to, sink, &html);
    }
}

extern "C" fn on_navigate(view: u32, url: Text, how: i32, main: bool, user: bool) -> bool {
    let how = match how {
        0 => Navigation::Link,
        1 => Navigation::Typed,
        2 => Navigation::Form,
        3 => Navigation::History,
        4 => Navigation::Reload,
        6 => Navigation::Redirect,
        _ => Navigation::Other,
    };
    handler().is_some_and(|h| h.navigate(&Going { view, url: &url.get(), how, main, user }))
}

extern "C" fn on_open(view: u32, url: Text, target: i32, user: bool) -> u32 {
    let target = match target {
        0 | 2 => Target::Window,
        3 => Target::Background,
        _ => Target::Tab,
    };
    handler().and_then(|h| h.open(view, &url.get(), target, user)).unwrap_or(0)
}

fn to_area(a: i64) -> Area {
    [Area::Top, Area::Bottom, Area::Over][(a & 0xff).clamp(0, 2) as usize]
}

extern "C" fn on_event(kind: i32, id: u64, a: i64, b: i64, s: Text, t: Text) {
    let Some(handler) = handler() else { return };
    let (s, t) = (s.get(), t.get());
    let n = id as u32;
    let view = |e| Event::View(n, e);
    let question = |kind, text, details| Event::Question { id, view: a as u32, kind, text, details };
    use ViewEvent::*;
    let event = match kind {
        0 => Event::Wake,
        1 => Event::Timer(id),
        2 => Event::WindowClose(n),
        3 => Event::WindowResized(n, a as i32),
        4 => Event::WindowActive(n),
        5 => Event::Bar { window: n, area: to_area(a), line: (a >> 8 & 0xff) as i32, x: b as i32, button: (a >> 16 & 0xff) as u8 },
        6 => Event::Input(n, s),
        7 => Event::Paste { window: n, at: a as usize, text: s },
        20 => view(Started),
        21 => view(Progress(a as i32)),
        22 => view(Finished(a != 0)),
        23 => view(Failed { url: t, text: s, kind: failure(a, b) }),
        24 => view(Url(s)),
        25 => view(Title(s)),
        26 => view(Hover(s)),
        27 => view(Scroll((a >= 0).then_some(a as i32))),
        28 => view(Audible(a != 0)),
        29 => view(Crashed(match a {
            1 => format!("ended with code {b}"),
            2 => "crashed".into(),
            _ => "was ended by another program, possibly because of too little memory".into(),
        })),
        30 => view(Fullscreen(a != 0)),
        31 => view(Close),
        32 => view(Print),
        33 => view(Console { level: a as u8, text: s, source: t }),
        34 => view(Found { number: a as i32, of: b as i32 }),
        50 => Event::Reply { id, frame: a as usize, value: (b != 0).then_some(s) },
        51 => question([Kind::Alert, Kind::Confirm, Kind::Prompt][b.clamp(0, 2) as usize], s, t),
        52 => question(Kind::Permission(permission(b)), s, t),
        53 => question(Kind::Certificate { overridable: b & 1 != 0 }, s, t),
        54 => question(Kind::Files { several: b == 1, directory: b == 2, new: b == 3 }, s, String::new()),
        55 => question(Kind::Login { proxy: b != 0 }, s, t),
        56 => Event::Download { id, view: a as u32, size: u64::try_from(b).ok().filter(|n| *n > 0), url: s, name: t },
        57 => {
            let state = match a {
                0 => DownloadState::Waiting,
                1 => DownloadState::Running,
                2 => DownloadState::Done,
                3 => DownloadState::Cancelled,
                _ => DownloadState::Failed(s),
            };
            Event::DownloadChanged { id, state, received: b.max(0) as u64 }
        }
        58 => Event::Cleared { id, done: a != 0 },
        59 => view(Printed { path: s, done: a != 0 }),
        _ => return,
    };
    handler.event(event);
}

/// From `QWebEngineLoadingInfo::ErrorDomain` and Chromium's error codes.
fn failure(domain: i64, code: i64) -> Failure {
    match (domain, code) {
        (-1, _) => Failure::Unseen,
        (_, -3) => Failure::Stopped,
        (_, -20 | -27..=-25 | -30) => Failure::Blocked,
        (7, _) => Failure::Status,
        (3, _) => Failure::Certificate,
        (2 | 6, _) => Failure::Connection,
        (0, 0) => Failure::Stopped,
        _ => Failure::Other,
    }
}

/// From `QWebEnginePermission::PermissionType`, and 100 and more for access to files.
fn permission(kind: i64) -> &'static str {
    match kind {
        1 => "microphone",
        2 => "camera",
        3 => "camera+microphone",
        4 | 5 => "screen",
        6 => "pointer",
        7 => "notifications",
        8 => "location",
        9 => "clipboard",
        10 => "fonts",
        100.. => "files",
        _ => "unknown",
    }
}

// ---- Keys ----

const SPECIAL: i32 = 0x0100_0000;
/// Without function keys and keys that are characters.
const NAMED: &[(i32, Name)] = &[
    (SPECIAL, Name::Escape),
    (SPECIAL + 0x01, Name::Tab),
    (SPECIAL + 0x03, Name::Backspace),
    (SPECIAL + 0x04, Name::Return),
    (SPECIAL + 0x06, Name::Insert),
    (SPECIAL + 0x07, Name::Delete),
    (SPECIAL + 0x10, Name::Home),
    (SPECIAL + 0x11, Name::End),
    (SPECIAL + 0x12, Name::Left),
    (SPECIAL + 0x13, Name::Up),
    (SPECIAL + 0x14, Name::Right),
    (SPECIAL + 0x15, Name::Down),
    (SPECIAL + 0x16, Name::PageUp),
    (SPECIAL + 0x17, Name::PageDown),
    (SPECIAL + 0x55, Name::Menu),
    (SPECIAL + 0x61, Name::Back),
    (SPECIAL + 0x62, Name::Forward),
    (-4, Name::MouseMiddle),
    (-2, Name::MouseRight),
    (-8, Name::Back),
    (-16, Name::Forward),
    (-1001, Name::WheelUp),
    (-1002, Name::WheelDown),
];
const F1: i32 = SPECIAL + 0x30;

fn to_key(code: i32, modifiers: u32, text: &str) -> Option<Key> {
    let (shift, ctrl, alt, meta) = (modifiers & 1 != 0, modifiers & 2 != 0, modifiers & 4 != 0, modifiers & 8 != 0);
    // The left button is for the page alone.
    let (code, shift) = match code {
        0x0100_0002 => (SPECIAL + 0x01, true),  // "Backtab"
        0x0100_0005 => (SPECIAL + 0x04, shift), // on the number pad
        c => (c, shift),
    };
    let name = if let Some((_, n)) = NAMED.iter().find(|(c, _)| *c == code) {
        *n
    } else if (F1..F1 + 24).contains(&code) {
        Name::F((code - F1 + 1) as u8)
    } else if code <= 0 || (code >= SPECIAL && text.is_empty()) {
        return None;
    } else {
        let mut typed = text.chars();
        let c = match (typed.next(), typed.next()) {
            (Some(c), None) if !c.is_control() && !ctrl => c,
            _ => char::from_u32(code as u32).filter(|c| !c.is_control())?,
        };
        Name::Char(c)
    };
    Some(Key { name, ctrl, alt, meta, shift }.normal())
}

fn from_key(key: &Key) -> (i32, u32, String) {
    let bits = u32::from(key.shift) | u32::from(key.ctrl) << 1 | u32::from(key.alt) << 2 | u32::from(key.meta) << 3;
    let plain = !key.ctrl && !key.alt && !key.meta;
    match key.name {
        Name::Char(c) => {
            let bits = if c.is_uppercase() { bits | 1 } else { bits };
            let code = c.to_uppercase().next().unwrap_or(c) as i32;
            (code, bits, if plain { c.to_string() } else { String::new() })
        }
        Name::F(n) => (F1 + i32::from(n) - 1, bits, String::new()),
        name => {
            let code = NAMED.iter().find(|(c, n)| *n == name && *c > 0).map_or(0, |(c, _)| *c);
            let text = match name {
                Name::Return if plain => "\r",
                Name::Tab if plain => "\t",
                _ => "",
            };
            (code, bits, text.into())
        }
    }
}

// ---- Calls to Qt ----

pub fn run(setup: Setup, guard: Arc<dyn Guard>, start: Start) -> i32 {
    // Every site in processes of its own. The engine only does this if asked to.
    let mut flags = vec!["--site-per-process".to_string()];
    flags.extend(setup.flags);
    PREFERS_DARK.set(setup.prefers_dark);
    if let Some(dark) = setup.prefers_dark {
        // Only the last one of these options counts.
        let name = "--blink-settings=";
        let others: Vec<String> = flags.extract_if(.., |f| f.starts_with(name)).map(|f| f[name.len()..].to_string()).collect();
        let all: Vec<String> = others.into_iter().chain([format!("preferredColorScheme={}", if dark { 0 } else { 1 })]).collect();
        flags.push(format!("{name}{}", all.join(",")));
    }
    let quoted: Vec<String> = flags.iter().map(|f| format!("\"{}\"", f.replace('"', "\"\"\""))).collect();
    crate::programs::set_only_here("QTWEBENGINE_CHROMIUM_FLAGS", quoted.join(" ").into());
    START.set(Some(start));
    let _ = GUARD.set(guard);
    let (storage, cache) = (setup.storage.to_string_lossy(), setup.cache.to_string_lossy());
    let raw = RawSetup {
        scheme: Text::new(&setup.scheme),
        storage: Text::new(&storage),
        cache: Text::new(&cache),
        user_agent: Text::new(&setup.user_agent),
        languages: Text::new(&setup.languages),
    };
    let callbacks = Callbacks {
        ready: on_ready,
        event: on_event,
        key: on_key,
        request: on_request,
        cookie: on_cookie,
        ask: on_ask,
        internal: on_internal,
        navigate: on_navigate,
        open: on_open,
    };
    let code = unsafe { br_run(Text::new(&setup.name), &raw, &callbacks) };
    HANDLER.set(None);
    code
}

struct Qt {
    /// What the configuration says, if it says something.
    prefers_dark: Option<bool>,
}

impl Backend for Qt {
    fn quit(&self, code: i32) {
        br_quit(code);
    }
    fn waker(&self) -> Arc<dyn Fn() + Send + Sync> {
        Arc::new(|| br_wake())
    }
    fn timer(&self, id: u64, after: Duration) {
        br_timer(id, i32::try_from(after.as_millis()).unwrap_or(i32::MAX));
    }
    fn versions(&self) -> Versions {
        let all = collect(|to, sink| unsafe { br_versions(to, sink) });
        let mut lines = all.lines().map(str::to_string);
        let mut next = || lines.next().unwrap_or_default();
        Versions { engine: next(), chromium: next(), security: next(), toolkit: next() }
    }
    fn clipboard(&self, primary: bool) -> String {
        collect(|to, sink| unsafe { br_clipboard(primary, to, sink) })
    }
    fn set_clipboard(&self, primary: bool, text: &str) {
        unsafe { br_set_clipboard(primary, Text::new(text)) }
    }
    fn set(&self, setting: EngineSetting) {
        unsafe {
            match setting {
                EngineSetting::Attribute(name, on) => {
                    br_attribute(Text::new(name), on);
                }
                EngineSetting::Font(which, family) => br_engine_font(Text::new(which), Text::new(family)),
                EngineSetting::FontSize(which, size) => br_engine_font_size(Text::new(which), size),
                EngineSetting::Spelling(languages) => br_spelling(Text::new(languages)),
            }
        }
    }

    fn font(&self, families: &str, size: TextSize) -> i32 {
        let (points, pixels) = match size {
            TextSize::Points(n) => (n, 0),
            TextSize::Pixels(n) => (0.0, n),
        };
        unsafe { br_font(Text::new(families), points, pixels) }
    }
    fn measure(&self, text: &str, bold: bool) -> i32 {
        unsafe { br_measure(Text::new(text), bold) }
    }
    fn prefers_dark(&self) -> bool {
        self.prefers_dark.unwrap_or_else(|| br_is_dark())
    }
    fn open_window(&self, window: WindowId, background: Colour) {
        br_window_open(window, background);
    }
    fn close_window(&self, window: WindowId) {
        br_window_close(window);
    }
    fn title(&self, window: WindowId, title: &str) {
        unsafe { br_window_title(window, Text::new(title)) }
    }
    fn fullscreen(&self, window: WindowId, on: bool) {
        br_window_fullscreen(window, on);
    }
    fn activate(&self, window: WindowId) {
        br_window_activate(window);
    }
    fn width(&self, window: WindowId) -> i32 {
        br_window_width(window)
    }
    fn draw(&self, window: WindowId, area: Area, d: &Drawing) {
        let raw = |i: &Item| RawItem {
            line: i.line,
            x: i.x,
            width: i.width,
            text: Text::new(&i.text),
            foreground: i.foreground,
            background: i.background,
            bold: i.bold.into(),
            elide: i.elide as u8,
            align: i.align as u8,
        };
        let items: Vec<RawItem> = d.items.iter().map(raw).collect();
        unsafe { br_draw(window, area as u8, d.lines, d.height, d.background, d.at_top, items.as_ptr(), items.len()) }
    }
    fn show_input(&self, window: WindowId, i: &Input) {
        br_input_show(window, i.area as u8, i.line, i.x, i.width, i.secret, i.foreground, i.background);
        br_input_cursor(window, i.cursor.shape as u8, i.cursor.width, i.cursor.blink, i.cursor.colour);
    }
    fn set_input(&self, window: WindowId, text: &str, cursor: Option<usize>, selected: usize) {
        unsafe { br_input_set(window, Text::new(text), cursor.map_or(-1, |c| c as i32), selected as i32) }
    }
    fn insert(&self, window: WindowId, text: &str) -> String {
        collect(|to, sink| unsafe { br_input_insert(window, Text::new(text), to, sink) })
    }
    fn cursor(&self, window: WindowId) -> usize {
        br_input_at(window) as usize
    }
    fn edit_line(&self, window: WindowId, action: &str, select: bool, spaces: bool) -> Option<String> {
        let mut done = false;
        let text = collect(|to, sink| done = unsafe { br_input_edit(window, Text::new(action), select, spaces, to, sink) });
        done.then_some(text)
    }
    fn hide_input(&self, window: WindowId) {
        br_input_hide(window);
    }

    fn scripts(&self, p: Profile, scripts: &[Script]) {
        let raw: Vec<RawScript> = scripts.iter().map(|s| RawScript { code: Text::new(&s.code), world: world(s.world) }).collect();
        unsafe { br_scripts(profile(p), raw.as_ptr(), raw.len()) }
    }
    fn open_view(&self, view: ViewId, window: WindowId, p: Profile) {
        br_view_open(view, window, profile(p));
    }
    fn move_view(&self, view: ViewId, window: WindowId) {
        br_view_move(view, window);
    }
    fn close_view(&self, view: ViewId) {
        br_view_close(view);
    }
    fn show(&self, window: WindowId, view: ViewId) {
        br_view_show(window, view);
    }
    fn focus(&self, view: ViewId) {
        br_view_focus(view);
    }
    fn load(&self, view: ViewId, url: &str) {
        unsafe { br_load(view, Text::new(url)) }
    }
    fn html(&self, view: ViewId, html: &str, url: &str) {
        unsafe { br_html(view, Text::new(html), Text::new(url)) }
    }
    fn go(&self, view: ViewId, steps: i32) {
        br_go(view, steps);
    }
    fn reload(&self, view: ViewId, everything: bool) {
        br_reload(view, everything);
    }
    fn stop(&self, view: ViewId) {
        br_stop(view);
    }
    fn history(&self, view: ViewId) -> History {
        let all = collect(|to, sink| unsafe { br_history(view, to, sink) });
        let mut lines = all.lines();
        let current = lines.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let entry = |l: &str| l.split_once('\t').map_or((l.to_string(), String::new()), |(u, t)| (u.into(), t.into()));
        History { current, entries: lines.map(entry).collect() }
    }
    fn page(&self, view: ViewId, s: PageSettings) {
        br_page(view, s.javascript, s.images, s.autoplay, s.force_dark);
    }
    fn zoom(&self, view: ViewId, percent: u32) {
        br_zoom(view, f64::from(percent) / 100.0);
    }
    fn background(&self, view: ViewId, colour: Colour) {
        br_background(view, colour);
    }
    fn mute(&self, view: ViewId, on: bool) {
        br_mute(view, on);
    }
    fn frames(&self, view: ViewId) -> Vec<Frame> {
        let frame = |i| Frame {
            url: collect(|to, sink| unsafe { br_frame_url(view, i, to, sink) }),
            parent: br_frame_place(view, i, true),
            place: br_frame_place(view, i, false),
        };
        (0..br_frames(view)).map(frame).collect()
    }
    fn script(&self, view: ViewId, frame: usize, w: World, code: &str, reply: u64) {
        unsafe { br_script(view, frame, world(w), Text::new(code), reply) }
    }
    fn find(&self, view: ViewId, text: &str, backward: bool, exact: bool) {
        unsafe { br_find(view, Text::new(text), backward, exact) }
    }
    fn click(&self, view: ViewId, x: f64, y: f64) {
        br_click(view, x, y);
    }
    fn hover(&self, view: ViewId, x: f64, y: f64) {
        br_hover(view, x, y);
    }
    fn press(&self, view: ViewId, key: &Key) {
        let (code, modifiers, text) = from_key(key);
        unsafe { br_press(view, code, modifiers, Text::new(&text)) }
    }
    fn edit(&self, view: ViewId, action: &str) {
        unsafe { br_edit(view, Text::new(action)) }
    }
    fn save(&self, view: ViewId, path: &str, format: SaveFormat) {
        unsafe { br_save(view, Text::new(path), format as i32) }
    }
    fn print(&self, view: ViewId, path: &str) {
        unsafe { br_print(view, Text::new(path)) }
    }
    fn fetch(&self, view: ViewId, url: &str, name: &str) {
        unsafe { br_fetch(view, Text::new(url), Text::new(name)) }
    }
    fn inspect(&self, view: ViewId, tools: ViewId) {
        br_inspect(view, tools);
    }

    fn answer(&self, question: u64, answer: Option<&str>) {
        unsafe { br_answer(question, answer.is_some(), Text::new(answer.unwrap_or(""))) }
    }
    fn download(&self, download: u64, path: Option<&str>) {
        unsafe { br_download(download, Text::new(path.unwrap_or(""))) }
    }

    fn cookies(&self, p: Profile) -> Vec<Cookie> {
        let all = collect(|to, sink| unsafe { br_cookies(profile(p), to, sink) });
        let cookie = |l: &str| {
            let mut parts = l.splitn(3, '\t').map(str::to_string);
            Some(Cookie { domain: parts.next()?, path: parts.next()?, name: parts.next()? })
        };
        all.lines().filter_map(cookie).collect()
    }
    fn load_cookies(&self, p: Profile, id: u64) {
        br_cookies_load(profile(p), id);
    }
    fn delete_cookie(&self, p: Profile, c: &Cookie) {
        unsafe { br_cookie_delete(profile(p), Text::new(&c.domain), Text::new(&c.path), Text::new(&c.name)) }
    }
    fn clear(&self, p: Profile, origins: &[String], id: u64) {
        unsafe { br_clear(profile(p), Text::new(&origins.join("\n")), id) }
    }
    fn clear_cache(&self, p: Profile) {
        br_clear_cache(profile(p));
    }
    fn clear_visited(&self, p: Profile) {
        br_clear_visited(profile(p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_from_qt() {
        let show = |code, modifiers, text| to_key(code, modifiers, text).map(|k| k.to_string());
        assert_eq!(show(0x41, 0, "a").as_deref(), Some("a"));
        assert_eq!(show(0x41, 1, "A").as_deref(), Some("A"));
        assert_eq!(show(0x41, 2, "\u{1}").as_deref(), Some("<Ctrl-a>"));
        assert_eq!(show(0x41, 3, "\u{1}").as_deref(), Some("<Ctrl-Shift-a>"));
        assert_eq!(show(0xc4, 0, "ä").as_deref(), Some("ä"));
        assert_eq!(show(0x3a, 1, ":").as_deref(), Some(":"));
        assert_eq!(show(0x20, 0, " ").as_deref(), Some("<Space>"));
        assert_eq!(show(SPECIAL, 0, "\u{1b}").as_deref(), Some("<Escape>"));
        assert_eq!(show(0x0100_0002, 1, "").as_deref(), Some("<Shift-Tab>"));
        assert_eq!(show(F1 + 11, 0, "").as_deref(), Some("<F12>"));
        assert_eq!(show(-1001, 2, "").as_deref(), Some("<Ctrl-WheelUp>"));
        // Shift, dead keys, and the left mouse button.
        assert_eq!((show(0x0100_0020, 1, ""), show(0x0100_1250, 0, ""), show(-1, 2, "")), (None, None, None));
    }

    #[test]
    fn keys_to_qt() {
        for text in ["a", "A", "ä", "<Ctrl-a>", "<Escape>", "<Shift-Tab>", "<F5>", "<Return>", "1"] {
            let key = crate::keys::parse(text).unwrap().remove(0);
            let (code, modifiers, typed) = from_key(&key);
            assert_eq!(to_key(code, modifiers, &typed).unwrap(), key, "{text}");
        }
    }
}
