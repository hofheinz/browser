//! What the browser needs from an engine and a toolkit, independent of which ones they are.
//!
//! There are two directions. The browser calls [`Backend`]. The backend calls [`Handler`]: with
//! [`Event`]s, which need no answer, and with a few questions that have to be answered at once.
//! Everything happens on one thread, except for what [`Guard`] is asked.
//!
//! A new engine needs an implementation of [`Backend`] and a line in [`run`]. It decides nothing
//! itself, and nothing outside of its module may refer to it.

#[cfg(feature = "qt")]
mod qt;

use crate::keys::Key;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

pub type WindowId = u32;
pub type ViewId = u32;

/// Starts the event loop and returns the exit code.
#[cfg(feature = "qt")]
pub fn run(setup: Setup, guard: Arc<dyn Guard>, start: impl FnOnce(Rc<dyn Backend>) -> Rc<dyn Handler> + 'static) -> i32 {
    qt::run(setup, guard, Box::new(start))
}

/// Without an engine, only the tests can run.
#[cfg(not(feature = "qt"))]
pub fn run(_: Setup, _: Arc<dyn Guard>, _: impl FnOnce(Rc<dyn Backend>) -> Rc<dyn Handler> + 'static) -> i32 {
    eprintln!("this program was built without an engine");
    1
}

/// What has to be known before the engine starts.
#[derive(Clone, Debug, Default)]
pub struct Setup {
    /// Name of the program, for the window manager.
    pub name: String,
    /// Directory for what sites store.
    pub storage: PathBuf,
    pub cache: PathBuf,
    /// Empty for that of the engine.
    pub user_agent: String,
    /// Like the header `Accept-Language`.
    pub languages: String,
    /// Scheme of the address that scripts of ours send their questions to.
    pub scheme: String,
    /// What pages are told about the colours that the user likes, unless the system knows it.
    pub prefers_dark: Option<bool>,
    /// Further options of the engine.
    pub flags: Vec<String>,
}

/// Where a tab keeps its data. All but `Normal` exist only in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Profile {
    Normal,
    Private,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Top,
    Bottom,
    /// Above the bars at the bottom, over the page.
    Over,
}

/// Opaque if the first byte is 0xff.
pub type Colour = u32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Elide {
    #[default]
    End,
    Start,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Centre,
    Right,
}

/// A piece of text in a line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    pub line: i32,
    pub x: i32,
    pub width: i32,
    pub text: String,
    pub foreground: Colour,
    pub background: Colour,
    pub bold: bool,
    pub elide: Elide,
    pub align: Align,
}

/// Content of an area.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Drawing {
    pub lines: i32,
    pub height: i32,
    pub background: Colour,
    pub items: Vec<Item>,
    /// Only for [`Area::Over`], which can be at both edges of the page.
    pub at_top: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Line,
    Block,
    Underline,
}

/// The cursor of the line for typing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub shape: Shape,
    /// How thick a line is.
    pub width: i32,
    /// For how many milliseconds it is visible, and then invisible. 0: always visible.
    pub blink: i32,
    pub colour: Colour,
}

/// Where the line for typing is, and how it looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    pub area: Area,
    pub line: i32,
    pub x: i32,
    pub width: i32,
    pub secret: bool,
    pub foreground: Colour,
    pub background: Colour,
    pub cursor: Cursor,
}

/// Scripts of ours run apart from those of the page, unless they have to change its objects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum World {
    Page,
    Own,
}

/// A document in a view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub url: String,
    /// The number of the frame that contains it, and which one it is there.
    pub parent: usize,
    pub place: usize,
}

/// Runs at the start of every document in every frame.
#[derive(Clone, Debug)]
pub struct Script {
    pub code: String,
    pub world: World,
}

/// Settings that have to apply before a page loads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageSettings {
    pub javascript: bool,
    pub images: bool,
    pub autoplay: bool,
    pub force_dark: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub current: usize,
    /// URL and title.
    pub entries: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cookie {
    pub domain: String,
    pub path: String,
    pub name: String,
}

impl Cookie {
    pub fn site(&self) -> String {
        crate::guard::site(&format!("https://{}/", self.domain.trim_start_matches('.')))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveFormat {
    Html,
    Complete,
    Mhtml,
}

/// Settings for all pages.
#[derive(Clone, Debug)]
pub enum EngineSetting<'a> {
    /// A switch of the engine, by name. Backends ignore names they do not know.
    Attribute(&'a str, bool),
    Font(&'a str, &'a str),
    /// In pixels; 0 for the size chosen by the engine.
    FontSize(&'a str, i32),
    Spelling(&'a str),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Versions {
    pub engine: String,
    /// The version of Chromium it is based on, if it is.
    pub chromium: String,
    /// The version of Chromium whose security fixes it contains.
    pub security: String,
    pub toolkit: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextSize {
    Points(f64),
    Pixels(i32),
}

/// Everything refers to windows and views by numbers that the browser chooses. Calls for numbers
/// that no longer exist do nothing.
pub trait Backend {
    fn quit(&self, code: i32);
    /// A function that causes [`Event::Wake`], from any thread.
    fn waker(&self) -> Arc<dyn Fn() + Send + Sync>;
    fn timer(&self, id: u64, after: Duration);
    fn versions(&self) -> Versions;
    fn clipboard(&self, primary: bool) -> String;
    fn set_clipboard(&self, primary: bool, text: &str);
    fn set(&self, setting: EngineSetting);

    /// Sets the font of all bars and returns the height of a line of text.
    fn font(&self, families: &str, size: TextSize) -> i32;
    fn measure(&self, text: &str, bold: bool) -> i32;
    /// Whether pages are asked to be dark.
    fn prefers_dark(&self) -> bool;
    /// `background`: until there is something else to be seen.
    fn open_window(&self, window: WindowId, background: Colour);
    /// Also closes the views that are still in it.
    fn close_window(&self, window: WindowId);
    fn title(&self, window: WindowId, title: &str);
    fn fullscreen(&self, window: WindowId, on: bool);
    fn activate(&self, window: WindowId);
    fn width(&self, window: WindowId) -> i32;
    fn draw(&self, window: WindowId, area: Area, drawing: &Drawing);
    fn show_input(&self, window: WindowId, input: &Input);
    /// Cursor at the end if `cursor` is `None`. Selects as many characters before it.
    fn set_input(&self, window: WindowId, text: &str, cursor: Option<usize>, selected: usize);
    /// Puts a text in place of what is selected, or at the cursor. Returns everything afterwards.
    fn insert(&self, window: WindowId, text: &str) -> String;
    /// Where that would be, in bytes.
    fn cursor(&self, window: WindowId) -> usize;
    /// Does one of [`crate::commands::LINE`], except for pasting. `select`: for movements. `spaces`:
    /// only spaces are between words. Returns everything afterwards, or `None` if there was nothing to do.
    fn edit_line(&self, window: WindowId, action: &str, select: bool, spaces: bool) -> Option<String>;
    fn hide_input(&self, window: WindowId);

    /// Replaces the scripts that run in all documents of a profile, also in frames of other sites.
    fn scripts(&self, profile: Profile, scripts: &[Script]);
    /// A new view is invisible until [`Backend::show`].
    fn open_view(&self, view: ViewId, window: WindowId, profile: Profile);
    fn move_view(&self, view: ViewId, window: WindowId);
    fn close_view(&self, view: ViewId);
    fn show(&self, window: WindowId, view: ViewId);
    fn focus(&self, view: ViewId);
    fn load(&self, view: ViewId, url: &str);
    fn html(&self, view: ViewId, html: &str, url: &str);
    fn go(&self, view: ViewId, steps: i32);
    fn reload(&self, view: ViewId, everything: bool);
    fn stop(&self, view: ViewId);
    fn history(&self, view: ViewId) -> History;
    fn page(&self, view: ViewId, settings: PageSettings);
    fn zoom(&self, view: ViewId, percent: u32);
    /// Colour behind a page, and before there is one. White if this is never called.
    fn background(&self, view: ViewId, colour: Colour);
    fn mute(&self, view: ViewId, on: bool);
    /// URLs of the frames of a page, now. The first one is the page itself.
    fn frames(&self, view: ViewId) -> Vec<Frame>;
    /// Runs a script in one of the frames [`Backend::frames`] has found last. The result arrives as
    /// [`Event::Reply`], if `reply` is not 0.
    fn script(&self, view: ViewId, frame: usize, world: World, code: &str, reply: u64);
    fn find(&self, view: ViewId, text: &str, backward: bool, exact: bool);
    /// Like the user, at a position in CSS pixels.
    fn click(&self, view: ViewId, x: f64, y: f64);
    fn hover(&self, view: ViewId, x: f64, y: f64);
    fn press(&self, view: ViewId, key: &Key);
    /// `copy`, `cut`, `paste`, `undo`, `redo`, `select-all` or `unselect`.
    fn edit(&self, view: ViewId, action: &str);
    fn save(&self, view: ViewId, path: &str, format: SaveFormat);
    fn print(&self, view: ViewId, path: &str);
    fn fetch(&self, view: ViewId, url: &str, name: &str);
    fn inspect(&self, view: ViewId, tools: ViewId);

    /// Answers a [`Event::Question`].
    fn answer(&self, question: u64, answer: Option<&str>);
    /// Starts a download, or cancels it.
    fn download(&self, download: u64, path: Option<&str>);

    /// Without those from earlier sessions, unless they were loaded.
    fn cookies(&self, profile: Profile) -> Vec<Cookie>;
    /// Loads them, and then causes [`Event::Cleared`].
    fn load_cookies(&self, profile: Profile, id: u64);
    fn delete_cookie(&self, profile: Profile, cookie: &Cookie);
    /// Deletes everything the origins have stored, and then causes [`Event::Cleared`].
    fn clear(&self, profile: Profile, origins: &[String], id: u64);
    fn clear_cache(&self, profile: Profile);
    /// Forgets which links were visited.
    fn clear_visited(&self, profile: Profile);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Alert,
    Confirm,
    Prompt,
    /// One of `camera`, `microphone`, `camera+microphone`, `location`, …
    Permission(&'static str),
    Certificate { overridable: bool },
    /// Several files may be chosen, a directory, or a name for a new one.
    Files { several: bool, directory: bool, new: bool },
    Login { proxy: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Wake,
    Timer(u64),
    WindowClose(WindowId),
    WindowResized(WindowId, i32),
    WindowActive(WindowId),
    /// A mouse button (1 to 3), or the wheel (4 up, 5 down), on a bar.
    Bar { window: WindowId, area: Area, line: i32, x: i32, button: u8 },
    Input(WindowId, String),
    /// Something copied is to be put into the line at a byte of its text. Nothing has happened yet,
    /// except that what was selected is gone.
    Paste { window: WindowId, at: usize, text: String },
    View(ViewId, ViewEvent),
    /// The result of a script as JSON, or nothing if there was no such frame.
    Reply { id: u64, frame: usize, value: Option<String> },
    /// Answered by [`Backend::answer`]. Details: for alerts, origin, newline, default; for
    /// certificates, what is wrong; for files, accepted types; for logins, the realm.
    Question { id: u64, view: ViewId, kind: Kind, text: String, details: String },
    Download { id: u64, view: ViewId, size: Option<u64>, url: String, name: String },
    DownloadChanged { id: u64, state: DownloadState, received: u64 },
    Cleared { id: u64, done: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadState {
    Waiting,
    Running,
    Done,
    Cancelled,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewEvent {
    Started,
    Progress(i32),
    Finished(bool),
    /// `secure` is false if the server could not be reached at all.
    Failed { url: String, text: String, kind: Failure },
    Url(String),
    Title(String),
    Hover(String),
    /// In percent, or nothing if everything is visible.
    Scroll(Option<i32>),
    Audible(bool),
    Crashed(String),
    Fullscreen(bool),
    Close,
    Print,
    Printed { path: String, done: bool },
    Console { level: u8, text: String, source: String },
    Found { number: i32, of: i32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The user, or a newer page, has stopped it; or it became a download.
    Stopped,
    /// An answer with an error code. The page that came with it is shown.
    Status,
    Blocked,
    Connection,
    Certificate,
    /// The page before is still there, and the reason is unknown.
    Unseen,
    Other,
}

/// How a page or frame came to be loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Navigation {
    Link,
    Typed,
    Form,
    History,
    Reload,
    Redirect,
    Other,
}

/// Type of a request, as in rules.
pub use browser_core::rules::RequestType;

#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    pub kind: RequestType,
    /// Whether it is the page of a tab itself.
    pub main: bool,
    pub method: &'a str,
    pub url: &'a str,
    /// URL of the page in the tab.
    pub page: &'a str,
    /// Origin of the document that asks; can be empty.
    pub initiator: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Block,
    /// Load this instead.
    Instead(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply {
    pub mime: String,
    pub body: Vec<u8>,
}

/// Decides about data that leaves or enters the browser. Called from any thread, and often.
pub trait Guard: Send + Sync {
    fn request(&self, request: &Request) -> Verdict;
    /// Whether an origin may use cookies and storage in a page.
    fn cookie(&self, profile: Profile, page: &str, origin: &str, third_party: bool) -> bool;
    /// Answers a request for an address with our own scheme. `origin` is what the engine says about
    /// the document that asks.
    fn ask(&self, profile: Profile, origin: &str, url: &str, message: &str) -> Reply;
}

/// A page or frame that is about to load.
#[derive(Clone, Copy, Debug)]
pub struct Going<'a> {
    pub view: ViewId,
    pub url: &'a str,
    pub how: Navigation,
    pub main: bool,
    /// Whether the user has just clicked or typed in the page.
    pub user: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Tab,
    Background,
    Window,
}

pub trait Handler {
    fn event(&self, event: Event);
    /// Whether the key was used. Otherwise, it goes to whatever has the focus. `held`: it was not pressed
    /// now, but before, and is still down.
    fn key(&self, window: WindowId, key: &Key, held: bool) -> bool;
    fn navigate(&self, going: &Going) -> bool;
    /// A page wants a new window. Returns a new view for it.
    fn open(&self, view: ViewId, url: &str, target: Target, user: bool) -> Option<ViewId>;
    /// HTML of a page of the browser itself.
    fn internal(&self, url: &str) -> Option<String>;
}
