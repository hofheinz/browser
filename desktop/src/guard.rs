//! Decides what pages may load, run and store, by asking the rules and filters of the shared core.
//!
//! The engine asks from several threads, so nothing here refers to windows or tabs.

use crate::backend::{self, Going, Navigation, PageSettings, Profile, Reply, Request, RequestType, Verdict, ViewId};
use crate::config;
use crate::dark::Dark;
use browser_core::engine::Engine;
use browser_core::filters::Replacement;
use browser_core::host;
use browser_core::policy::{Incoming, Location, PagePlan, Reason};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn is_web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// What rules call the pages of the browser itself, which have no host.
pub const OWN_PAGES: &str = "browser-scheme";

/// What the rules for an address are for: its host, if it has one.
pub fn host(url: &str) -> &str {
    if url.starts_with("browser:") { OWN_PAGES } else { host::of_url(url).unwrap_or("") }
}

/// The registrable domain of an address, or its whole host.
pub fn site(url: &str) -> String {
    host::site(host::of_url(url).unwrap_or("")).to_string()
}

/// Scheme, host and port.
pub fn origin(url: &str) -> Option<String> {
    if !is_web(url) {
        return None;
    }
    let (_, host, _) = crate::bars::parts(url);
    let (scheme, usual) = if url.starts_with("https") { ("https", ":443") } else { ("http", ":80") };
    Some(format!("{scheme}://{}", host.strip_suffix(usual).unwrap_or(host).to_ascii_lowercase()))
}

/// Whether the address is this computer, which needs no encryption.
fn is_local(url: &str) -> bool {
    let name = host::of_url(url).unwrap_or("");
    name == "localhost" || name.ends_with(".localhost") || name.starts_with("127.") || name == "::1" || name == "[::1]"
}

/// What happened to a request.
#[derive(Clone, Debug)]
pub struct Entry {
    pub url: String,
    pub kind: RequestType,
    pub blocked: bool,
    pub reason: String,
}

#[derive(Default)]
struct PageLog {
    blocked: usize,
    entries: VecDeque<Entry>,
}

const MAX_PAGES: usize = 60;
const MAX_ENTRIES: usize = 500;

/// Requests by page, the latest pages last.
#[derive(Default)]
struct Log(Vec<(String, PageLog)>);

fn page_key(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

impl Log {
    fn begin(&mut self, page: &str) {
        let key = page_key(page);
        self.0.retain(|(p, _)| p != key);
        if self.0.len() >= MAX_PAGES {
            self.0.remove(0);
        }
        self.0.push((key.into(), PageLog::default()));
    }

    fn add(&mut self, page: &str, entry: Entry) {
        let key = page_key(page);
        if !self.0.iter().any(|(p, _)| p == key) {
            self.begin(page);
        }
        if let Some((_, log)) = self.0.iter_mut().find(|(p, _)| p == key) {
            log.blocked += usize::from(entry.blocked);
            if log.entries.len() >= MAX_ENTRIES {
                log.entries.pop_front();
            }
            log.entries.push_back(entry);
        }
    }
}

/// Origins that may have stored something, by the site of the page where they did. A copy is on
/// the disk while the browser runs, so that the data can still be deleted after a crash.
struct Stored {
    path: PathBuf,
    sites: BTreeMap<String, BTreeSet<String>>,
}

impl Stored {
    fn load(path: PathBuf) -> Self {
        let mut stored = Self { path, sites: BTreeMap::new() };
        for line in std::fs::read_to_string(&stored.path).unwrap_or_default().lines() {
            if let Some((site, origin)) = line.split_once(' ') {
                stored.sites.entry(site.into()).or_default().insert(origin.into());
            }
        }
        stored
    }

    fn save(&self) {
        if self.sites.is_empty() {
            let _ = std::fs::remove_file(&self.path);
            return;
        }
        let text: String = self.sites.iter().flat_map(|(s, all)| all.iter().map(move |o| format!("{s} {o}\n"))).collect();
        if let Err(e) = config::write(&self.path, text.as_bytes()) {
            eprintln!("{}: {e}", self.path.display());
        }
    }
}

/// Something a script of ours has to say to the browser.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// An address of the same origin.
    pub page: String,
    pub what: String,
    pub data: Value,
}

/// What to do with a page that is about to load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Go(PageSettings),
    /// A frame: nothing to change.
    GoOn,
    Refuse,
    /// Form data would be sent without encryption.
    Insecure,
    /// For another program.
    External,
}

/// Scheme of the addresses of harmless scripts, pictures and so on instead of blocked ones. Known to
/// the backend, too.
pub const RESOURCES: &str = "browser-resource";

/// What a page gets instead of something blocked.
struct Given {
    name: String,
    replacement: Replacement,
    once: bool,
}

pub struct Guard {
    pub engine: Engine,
    /// Scheme of the address of our scripts' questions.
    pub scheme: String,
    /// What each view shows or is about to show.
    views: Mutex<HashMap<ViewId, String>>,
    log: Mutex<Log>,
    stored: Mutex<Stored>,
    notes: Mutex<Vec<Note>>,
    waker: OnceLock<Arc<dyn Fn() + Send + Sync>>,
    /// Hosts that may be used without encryption until the browser ends.
    insecure: Mutex<HashSet<String>>,
    dark: Mutex<Dark>,
    /// Addresses that were tried with encryption, and what they were before.
    encrypted: Mutex<VecDeque<(String, String)>>,
    replacements: Mutex<VecDeque<Given>>,
    encrypted_first: AtomicBool,
    images: AtomicBool,
}

impl Guard {
    /// `rules` is the directory of the core, `state` the one for files that only matter here.
    pub fn open(rules: &Path, state: &Path, languages: &[String], scheme: &str) -> std::io::Result<Self> {
        Ok(Self {
            engine: Engine::open(rules, languages)?,
            scheme: scheme.into(),
            views: Mutex::default(),
            log: Mutex::default(),
            stored: Mutex::new(Stored::load(state.join("stored"))),
            notes: Mutex::default(),
            waker: OnceLock::new(),
            insecure: Mutex::default(),
            dark: Mutex::default(),
            encrypted: Mutex::default(),
            replacements: Mutex::default(),
            encrypted_first: AtomicBool::new(true),
            images: AtomicBool::new(true),
        })
    }

    pub fn set_waker(&self, waker: Arc<dyn Fn() + Send + Sync>) {
        let _ = self.waker.set(waker);
    }

    pub fn configure(&self, encrypted_first: bool, images: bool) {
        self.encrypted_first.store(encrypted_first, Ordering::Relaxed);
        self.images.store(images, Ordering::Relaxed);
    }

    // ---- Pages ----

    pub fn plan(&self, url: &str) -> PagePlan {
        if url.starts_with("browser:") { self.engine.plan(&format!("https://{OWN_PAGES}/")) } else { self.engine.plan(url) }
    }

    fn page_settings(&self, url: &str) -> PageSettings {
        let plan = self.plan(url);
        PageSettings { javascript: plan.javascript, images: self.images.load(Ordering::Relaxed), autoplay: plan.autoplay, force_dark: plan.dark == "force" }
    }

    pub fn decide(&self, going: &Going) -> Step {
        let url = going.url;
        let scheme = url.split(':').next().unwrap_or("");
        if !going.main {
            return match scheme {
                "http" | "https" | "about" | "data" | "blob" | "chrome-extension" | "devtools" => Step::GoOn,
                _ => Step::Refuse,
            };
        }
        // Pages cannot open what belongs to the browser or to this computer.
        if matches!(scheme, "browser" | "file" | "view-source" | "devtools") {
            let from = self.shown(going.view);
            let is_ours = ["browser:", "file:", "view-source:", "devtools:", "data:"].iter().any(|s| from.starts_with(s));
            match going.how {
                Navigation::Typed | Navigation::History | Navigation::Reload => {}
                Navigation::Redirect => return Step::Refuse,
                _ if !is_ours => return Step::Refuse,
                _ => {}
            }
        }
        match scheme {
            "http" => {
                // Everything else is changed on its way. To refuse it and to load another address
                // instead would be too early for the engine, which then sometimes does neither.
                if going.how == Navigation::Form && self.must_encrypt(url) { Step::Insecure } else { Step::Go(self.page_settings(url)) }
            }
            "https" | "about" | "data" | "blob" | "file" | "view-source" | "browser" | "devtools" | "chrome-extension" => Step::Go(self.page_settings(url)),
            "javascript" => Step::Refuse,
            s if s == self.scheme || s == RESOURCES => Step::Refuse,
            // Not by itself, or a page could ask again and again.
            _ if going.user || going.how == Navigation::Typed => Step::External,
            _ => Step::Refuse,
        }
    }

    fn must_encrypt(&self, url: &str) -> bool {
        url.starts_with("http:")
            && self.encrypted_first.load(Ordering::Relaxed)
            && !is_local(url)
            && !self.plan(url).allow_http
            && !lock(&self.insecure).contains(host::of_url(url).unwrap_or(""))
    }

    /// The address without encryption that was replaced by this one. Only tells it once.
    pub fn instead_of(&self, url: &str) -> Option<String> {
        let mut all = lock(&self.encrypted);
        let i = all.iter().position(|(with, _)| with == url)?;
        all.remove(i).map(|(_, without)| without)
    }

    pub fn allow_insecure(&self, url: &str) {
        lock(&self.insecure).insert(host::of_url(url).unwrap_or("").into());
    }

    /// Called as soon as a page begins to load, and when its address changes.
    pub fn shows(&self, view: ViewId, url: &str) {
        lock(&self.views).insert(view, url.into());
    }

    pub fn shown(&self, view: ViewId) -> String {
        lock(&self.views).get(&view).cloned().unwrap_or_default()
    }

    pub fn closed(&self, view: ViewId) {
        lock(&self.views).remove(&view);
    }

    pub fn take_notes(&self) -> Vec<Note> {
        std::mem::take(&mut lock(&self.notes))
    }

    // ---- Requests ----

    /// How many requests of a page were blocked.
    pub fn blocked(&self, page: &str) -> usize {
        let key = page_key(page);
        lock(&self.log).0.iter().find(|(p, _)| p == key).map_or(0, |(_, l)| l.blocked)
    }

    pub fn requests(&self, page: &str) -> Vec<Entry> {
        let key = page_key(page);
        lock(&self.log).0.iter().find(|(p, _)| p == key).map_or(Vec::new(), |(_, l)| l.entries.iter().cloned().collect())
    }

    pub fn forget_requests(&self) {
        lock(&self.log).0.clear();
        lock(&self.encrypted).clear();
    }

    /// Whether a page may open a window.
    pub fn popup(&self, opener: &str, url: &str) -> Result<(), String> {
        if !self.plan(opener).popups {
            return Err("no-popups".into());
        }
        let answer = self.engine.check_popup(opener, url);
        if answer.block { Err(reason(answer.reason.as_ref())) } else { Ok(()) }
    }

    // ---- Stored data ----

    /// Sites that may have stored something, all or only those where some of it is not to be kept.
    pub fn stored_sites(&self, all: bool) -> Vec<String> {
        let sites = lock(&self.stored).sites.clone();
        let keeps = |o: &String| {
            let plan = self.plan(&format!("{o}/"));
            plan.storage == "allow" && plan.cookies == "allow"
        };
        sites.into_iter().filter(|(_, origins)| all || !origins.iter().all(keeps)).map(|(s, _)| s).collect()
    }

    fn remember(&self, page: &str, origin: &str) {
        let site = site(page);
        let mut stored = lock(&self.stored);
        if stored.sites.get(&site).is_some_and(|all| all.contains(origin)) {
            return;
        }
        stored.sites.entry(site).or_default().insert(origin.into());
        stored.save();
    }

    /// Origins that may have stored something while pages of these sites were open.
    pub fn origins(&self, sites: &BTreeSet<String>) -> BTreeSet<String> {
        let stored = lock(&self.stored);
        stored.sites.iter().filter(|(s, _)| sites.contains(*s)).flat_map(|(_, o)| o).cloned().collect()
    }

    /// Origins whose storage is to be deleted now that these sites are closed, or also those that
    /// may keep it. The others count as deleted after `forget`.
    pub fn origins_to_clear(&self, sites: &BTreeSet<String>, all: bool) -> Vec<String> {
        self.origins(sites).into_iter().filter(|o| all || self.plan(&format!("{o}/")).storage != "allow").collect()
    }

    pub fn forget(&self, sites: &BTreeSet<String>, all: bool) {
        let gone: BTreeSet<String> = self.origins_to_clear(sites, all).into_iter().collect();
        let mut stored = lock(&self.stored);
        for (_, origins) in stored.sites.iter_mut().filter(|(s, _)| sites.contains(*s)) {
            origins.retain(|o| !gone.contains(o));
        }
        stored.sites.retain(|_, origins| !origins.is_empty());
        stored.save();
    }

    /// Whether there are sites whose cookies stay.
    pub fn may_keep_cookies(&self) -> bool {
        self.engine.store().records().list("switch").any(|(k, v)| k.starts_with("cookies:") && v == "allow")
    }

    /// Whether a cookie of this domain stays after its site was closed.
    pub fn keeps_cookies(&self, domain: &str) -> bool {
        self.plan(&format!("https://{}/", domain.trim_start_matches('.'))).cookies == "allow"
    }

    // ---- Our scripts ----

    fn frame(&self, location: &Location) -> Value {
        if !is_web(location.tab) && !is_web(location.origin) {
            return json!({"noStorage": false, "invert": false, "csp": [], "calls": [], "filter": false, "hide": [], "style": [], "procedural": [], "generic": false});
        }
        let mut plan = self.engine.frame(location);
        plan.invert = false;
        // The engine refuses everything else by itself.
        let page = self.plan(&location.page());
        plan.no_storage = page.storage == "block" && page.cookies != "block";
        let mut plan = json!(plan);
        plan["dark"] = self.dark_style(&location.page(), &location.document());
        plan
    }

    pub fn set_dark(&self, dark: Dark) -> bool {
        let mut old = lock(&self.dark);
        let changed = *old != dark;
        *old = dark;
        changed
    }

    /// The dark style for a document in a page, if it gets one.
    pub fn dark_style(&self, page: &str, document: &str) -> Value {
        if self.plan(page).dark == "css" { lock(&self.dark).of(document) } else { Value::Null }
    }

    /// The pages to which a document can belong. Nobody says to which tab.
    fn pages(&self, href: &str, top: &str) -> Vec<String> {
        if top.is_empty() {
            return vec![href.into()];
        }
        let views = lock(&self.views);
        let all: BTreeSet<&String> = views.values().filter(|url| origin(url).as_deref() == Some(top)).collect();
        if all.is_empty() { vec![format!("{top}/")] } else { all.into_iter().cloned().collect() }
    }

    fn answer(&self, origin: &str, message: &str) -> Value {
        let Ok(Value::Array(parts)) = serde_json::from_str(message) else { return Value::Null };
        let text = |i: usize| parts.get(i).and_then(Value::as_str).unwrap_or("");
        match text(0) {
            what @ ("frame" | "generic") => {
                let (mut href, mut claimed, top) = (text(1).to_string(), text(2), text(3));
                // What the engine says counts more than what the document says.
                if is_web(origin) && self::origin(origin).as_deref() != Some(claimed) {
                    claimed = origin;
                    href = format!("{origin}/");
                }
                let location = Location { tab: &self.pages(&href, top)[0], href: &href, origin: claimed, top };
                if what == "frame" {
                    return self.frame(&location);
                }
                let names: (Vec<String>, Vec<String>) = serde_json::from_str(text(4)).unwrap_or_default();
                json!(self.engine.generic(&location, &names.0, &names.1))
            }
            "blocked" => json!(self.pages(text(1), text(2)).iter().any(|page| self.requests(page).iter().any(|e| e.blocked && e.url == text(3)))),
            "report" => {
                let report: Value = serde_json::from_str(text(3)).unwrap_or_default();
                let part = |name: &str| report[name].as_str().unwrap_or("").to_string();
                let kind = if part("directive").starts_with("script") { RequestType::InlineScript } else { RequestType::Other };
                // Requests are in the log already.
                if !is_web(&part("url")) {
                    lock(&self.log).add(&self.pages(text(1), text(2))[0], Entry { url: part("url"), kind, blocked: true, reason: part("directive") });
                }
                Value::Null
            }
            "note" => {
                lock(&self.notes).push(Note { page: self.pages(text(1), text(2)).remove(0), what: text(3).into(), data: parts.get(4).cloned().unwrap_or_default() });
                if let Some(wake) = self.waker.get() {
                    wake();
                }
                Value::Null
            }
            _ => Value::Null,
        }
    }
}

/// The encrypted address instead of an unencrypted one.
pub fn encrypted(url: &str) -> String {
    let url = format!("https{}", url.strip_prefix("http").unwrap_or(url));
    let (scheme, host, after) = crate::bars::parts(&url);
    format!("{scheme}{}{}", host.strip_suffix(":80").unwrap_or(host), if after.is_empty() { "/" } else { after })
}

fn reason(reason: Option<&Reason>) -> String {
    match reason {
        Some(Reason::Rule(rule)) => rule.clone(),
        Some(Reason::Trusted(rule)) => format!("trusted: {rule}"),
        Some(Reason::Filter(f)) => {
            let v = json!(f);
            let part = |name: &str| v[name].as_str().unwrap_or("").to_string();
            format!("{} ({})", part("filter"), part("list"))
        }
        None => String::new(),
    }
}

impl backend::Guard for Guard {
    fn request(&self, r: &Request) -> Verdict {
        if let Some(name) = r.url.strip_prefix(RESOURCES) {
            // Whoever asks for something else finds nothing here, as in any browser.
            let is_given = lock(&self.replacements).iter().any(|g| name.strip_prefix(':') == Some(&g.name));
            return if is_given { Verdict::Allow } else { Verdict::Block };
        }
        if !is_web(r.url) && !r.url.starts_with("ws") {
            return Verdict::Allow;
        }
        if r.main && self.must_encrypt(r.url) {
            let instead = encrypted(r.url);
            let mut all = lock(&self.encrypted);
            all.truncate(50);
            all.push_front((instead.clone(), r.url.into()));
            return Verdict::Instead(instead);
        }
        let page = if r.main { r.url } else { r.page };
        if r.main {
            lock(&self.log).begin(page);
        }
        let incoming = Incoming { page, url: r.url, method: r.method, main_frame: r.main, headers: "" };
        let answer = self.engine.check_known(&incoming, r.initiator, r.kind);
        if !page.is_empty() {
            let entry = Entry { url: r.url.into(), kind: r.kind, blocked: answer.block, reason: reason(answer.reason.as_ref()) };
            lock(&self.log).add(page, entry);
        }
        if !answer.block {
            return answer.rewritten.filter(|u| u != r.url).map_or(Verdict::Allow, Verdict::Instead);
        }
        // Some filters replace scripts by harmless ones, so that pages still work.
        let Some(replacement) = answer.replacement else { return Verdict::Block };
        // Pages can see this address. So it must neither be one that can be asked for something, nor
        // the same for two pages, nor lead anywhere without having been given away.
        let name = crate::random_hex();
        let url = format!("{RESOURCES}:{name}");
        // Videos are asked for several times. Everything else only once: a name that still worked on
        // another site would tell that it is the same browser.
        let once = r.kind != RequestType::Media;
        let mut all = lock(&self.replacements);
        all.truncate(100);
        all.push_front(Given { name, replacement, once });
        Verdict::Instead(url)
    }

    fn cookie(&self, profile: Profile, page: &str, origin: &str, third_party: bool) -> bool {
        let page = if is_web(page) { page } else { origin };
        if !is_web(page) {
            return true;
        }
        let plan = self.plan(page);
        if plan.cookies == "block" || (third_party && !plan.third_party_cookies) {
            return false;
        }
        if profile == Profile::Normal
            && let Some(origin) = self::origin(origin)
        {
            self.remember(page, &origin);
        }
        true
    }

    fn ask(&self, _: Profile, origin: &str, url: &str, message: &str) -> Reply {
        let (scheme, name) = url.split_once(':').unwrap_or_default();
        if scheme == RESOURCES {
            let mut all = lock(&self.replacements);
            let Some(at) = all.iter().position(|g| g.name == name) else { return Reply::default() };
            let given = if all[at].once { all.remove(at).expect("found").replacement } else { all[at].replacement.clone() };
            return Reply { mime: given.mime, body: given.body };
        }
        if scheme != self.scheme || name != "ask" {
            return Reply::default();
        }
        Reply { mime: "application/json".into(), body: self.answer(origin, message).to_string().into_bytes() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Guard as _;

    fn guard(rules: &str) -> (Guard, PathBuf) {
        let directory = std::env::temp_dir().join(format!("browser-guard-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let g = Guard::open(&directory.join("rules"), &directory, &[], "xq").unwrap();
        g.engine.set_rules_text(rules).unwrap();
        (g, directory)
    }

    fn going(url: &str) -> Going<'_> {
        Going { view: 1, url, how: Navigation::Link, main: true, user: true }
    }

    const PAGE: &str = "https://www.page.example/x";

    fn request<'a>(url: &'a str, kind: RequestType) -> Request<'a> {
        Request { kind, main: kind == RequestType::Document, method: "GET", url, page: PAGE, initiator: "https://www.page.example" }
    }

    #[test]
    fn origins() {
        assert_eq!(origin("https://A.example:443/x?y").as_deref(), Some("https://a.example"));
        assert_eq!(origin("http://u:p@a.example:8080#z").as_deref(), Some("http://a.example:8080"));
        assert_eq!((origin("about:blank"), origin("file:///x")), (None, None));
        assert_eq!(encrypted("http://a.example:80/x"), "https://a.example/x");
        assert_eq!(encrypted("http://a.example"), "https://a.example/");
        assert_eq!(encrypted("http://a.example:8080/?q"), "https://a.example:8080/?q");
    }

    #[test]
    fn pages() {
        let (g, d) = guard("no-scripting: js.example true\nallow-http: old.example true\ndark: js.example force");
        let Step::Go(s) = g.decide(&going("https://js.example/")) else { panic!() };
        assert!(!s.javascript && s.images && !s.autoplay && s.force_dark);
        assert!(matches!(g.decide(&going("https://a.example/")), Step::Go(s) if s.javascript && !s.force_dark));
        let main = |url: &str| g.request(&request(url, RequestType::Document));
        assert!(matches!(g.decide(&going("http://a.example/x")), Step::Go(_)));
        assert_eq!(main("http://a.example/x"), Verdict::Instead("https://a.example/x".into()));
        assert_eq!((g.instead_of("https://a.example/x").as_deref(), g.instead_of("https://a.example/x")), (Some("http://a.example/x"), None));
        assert_eq!((main("https://a.example/x"), main("http://old.example/")), (Verdict::Allow, Verdict::Allow));
        g.shows(1, "browser:start");
        for url in ["http://old.example/", "http://localhost:1/", "http://127.0.0.1/", "browser:help", "about:blank"] {
            assert!(matches!(g.decide(&going(url)), Step::Go(_)), "{url}");
        }
        g.allow_insecure("http://a.example/y");
        assert_eq!(main("http://a.example/x"), Verdict::Allow);
        assert_eq!(g.decide(&Going { how: Navigation::Form, ..going("http://b.example/") }), Step::Insecure);
        assert_eq!(g.decide(&going("mailto:a@b.example")), Step::External);
        assert_eq!(g.decide(&Going { user: false, ..going("mailto:a@b.example") }), Step::Refuse);
        g.shows(1, PAGE);
        assert_eq!((g.decide(&going("browser:help")), g.decide(&going("file:///etc/x"))), (Step::Refuse, Step::Refuse));
        assert!(matches!(g.decide(&Going { how: Navigation::Typed, ..going("browser:help") }), Step::Go(_)));
        g.shows(1, "about:blank");
        assert_eq!(g.decide(&going("browser:help")), Step::Refuse);
        g.shows(1, "browser:start");
        assert_eq!(g.decide(&Going { how: Navigation::Redirect, ..going("browser:help") }), Step::Refuse);
        assert_eq!((g.decide(&going("xq:ask")), g.decide(&going("javascript:1"))), (Step::Refuse, Step::Refuse));
        assert_eq!(g.decide(&Going { main: false, ..going("mailto:a@b.example") }), Step::Refuse);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn requests_are_checked_and_logged() {
        let (g, d) = guard("* * 3p-frame block");
        g.engine.set_user_filters("||ads.example^\n||r.example^$script,redirect=noopjs\n||clean.example^$removeparam=utm");
        g.engine.compile_if_needed();
        assert_eq!(g.request(&request(PAGE, RequestType::Document)), Verdict::Allow);
        assert_eq!(g.request(&request("https://ads.example/x.png", RequestType::Image)), Verdict::Block);
        assert_eq!(g.request(&request("https://f.example/", RequestType::Frame)), Verdict::Block);
        assert_eq!(g.request(&request("https://f.example/", RequestType::Image)), Verdict::Allow);
        assert_eq!((g.blocked(PAGE), g.requests(PAGE).len()), (2, 4));
        assert!(g.requests(PAGE)[1].reason.contains("||ads.example^"), "{:?}", g.requests(PAGE));
        let Verdict::Instead(url) = g.request(&request("https://r.example/x.js", RequestType::Script)) else { panic!() };
        let reply = g.ask(Profile::Normal, "", &url, "");
        assert!(reply.mime.contains("javascript") && !reply.body.is_empty());
        assert_eq!(g.request(&request("https://clean.example/?utm=1&a=2", RequestType::Document)), Verdict::Instead("https://clean.example/?a=2".into()));
        // A new visit begins at zero.
        g.request(&request(PAGE, RequestType::Document));
        assert_eq!(g.blocked(&format!("{PAGE}#part")), 0);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cookies_and_what_is_left_behind() {
        let (g, d) = guard("cookies: no.example block\ncookies: keep.example allow\nstorage: keep.example allow\n3p-cookies: open.example allow");
        let may = |page: &str, origin: &str| g.cookie(Profile::Normal, page, origin, site(page) != site(origin));
        assert!(may("https://a.example/", "https://a.example/") && !may("https://a.example/", "https://b.example/"));
        assert!(!may("https://no.example/", "https://no.example/") && may("https://keep.example/", "https://keep.example/"));
        assert!(may("https://open.example/", "https://b.example/"));
        g.cookie(Profile::Private, "https://p.example/", "https://p.example/", false);
        assert_eq!(g.stored_sites(false), ["a.example", "open.example"]);
        assert_eq!(g.stored_sites(true), ["a.example", "keep.example", "open.example"]);
        // The same after a crash.
        drop(g);
        let g = Guard::open(&d.join("rules"), &d, &[], "xq").unwrap();
        g.engine.set_rules_text("cookies: keep.example allow\nstorage: keep.example allow").unwrap();
        let sites = BTreeSet::from(["a.example".to_string(), "open.example".into()]);
        assert_eq!(g.origins_to_clear(&sites, false), ["https://a.example", "https://b.example"]);
        g.forget(&sites, false);
        g.forget(&BTreeSet::from(["keep.example".to_string()]), false);
        assert_eq!(g.stored_sites(true), ["keep.example"]);
        g.forget(&BTreeSet::from(["keep.example".to_string()]), true);
        assert!(g.stored_sites(true).is_empty() && !d.join("stored").exists());
        assert!(!g.keeps_cookies(".a.example") && g.keeps_cookies("x.keep.example") && g.may_keep_cookies());
        g.engine.set_rules_text("cookies: keep.example session").unwrap();
        assert!(!g.may_keep_cookies());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn questions_of_scripts() {
        let (g, d) = guard("storage: page.example block");
        g.engine.set_user_filters("page.example##.ad\nother.example##.other");
        g.engine.compile_if_needed();
        g.shows(7, PAGE);
        let ask = |origin: &str, message: Value| -> Value { serde_json::from_slice(&g.ask(Profile::Normal, origin, "xq:ask", &message.to_string()).body).unwrap() };
        let own = json!(["frame", PAGE, "https://www.page.example", ""]);
        let plan = ask("https://www.page.example/", own.clone());
        assert_eq!((&plan["hide"], &plan["noStorage"]), (&json!([".ad"]), &json!(true)));
        // A document that lies about its origin gets what belongs to its real one.
        assert_eq!(ask("https://other.example/", json!(["frame", PAGE, "https://www.page.example", "https://www.page.example"]))["hide"], json!([".other"]));
        g.request(&request("https://t.example/x", RequestType::Image));
        for (top, url, expected) in [("", PAGE, true), ("https://www.page.example", "https://f.example/", true), ("https://z.example", "https://f.example/", false)] {
            g.engine.set_user_filters("||u.example^");
            g.engine.compile_if_needed();
            g.request(&request("https://u.example/x", RequestType::Image));
            assert_eq!(ask("", json!(["blocked", url, top, "https://u.example/x"])), json!(expected), "{top}");
        }
        assert_eq!(ask("", json!(["note", "https://f.example/", "https://www.page.example", "focus", true])), Value::Null);
        assert_eq!(g.take_notes(), [Note { page: PAGE.into(), what: "focus".into(), data: json!(true) }]);
        assert_eq!(ask("", json!("nonsense")), Value::Null);
        g.shows(7, "browser:help");
        assert_eq!(ask("", json!(["frame", "browser:help", "null", ""]))["filter"], json!(false));
        std::fs::remove_dir_all(d).unwrap();
    }
}
