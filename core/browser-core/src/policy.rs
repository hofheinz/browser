//! What rules, switches and filter lists together mean for a page and its requests, in terms of
//! what an engine like WebView can enforce.
//!
//! Two mechanisms complement each other:
//!
//! - The **interceptor** sees the URL and headers of most requests, but neither their type nor the
//!   targets of redirects, and no WebSockets.
//! - A **content security policy**, added to each document, is enforced by the engine itself. It
//!   knows types and redirects, but can only express "nothing except these hosts".

use crate::filters::{FilterMatch, Filters, Replacement};
use crate::host;
use crate::rules::{Action, Match, RequestType};
use crate::store::{Decision, Store};
use serde::Serialize;
use std::collections::BTreeSet;

/// Third-party host without rules of its own.
const UNKNOWN_HOST: &str = "unknown.invalid";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PagePlan {
    /// The directive that makes the page trusted.
    pub trusted: Option<String>,
    pub host: String,
    pub site: String,
    pub javascript: bool,
    /// `allow`, `session` or `block`.
    pub cookies: String,
    pub storage: String,
    pub third_party_cookies: bool,
    /// Name of the separate cookie jar, or empty.
    pub container: String,
    /// Policies to add to every document of the page.
    pub csp: Vec<String>,
}

pub fn plan(store: &Store, filters: &Filters, page: &str) -> PagePlan {
    let page_host = host::of_url(page).unwrap_or("");
    let switch = |name: &str| store.switch(name, page_host).value.to_string();
    let trusted = store.trusted(page).map(str::to_string);
    let container = switch("container");
    PagePlan {
        host: page_host.into(),
        site: host::site(page_host).into(),
        javascript: trusted.is_some() || switch("no-scripting") != "true",
        cookies: switch("cookies"),
        storage: switch("storage"),
        third_party_cookies: switch("3p-cookies") == "allow",
        container: if container == "none" { String::new() } else { container },
        csp: if trusted.is_some() { Vec::new() } else { page_csp(store, filters, page) },
        trusted,
    }
}

/// Types with a CSP directive of their own. The first one stands for all others.
const DIRECTIVES: &[(RequestType, &str)] = &[
    (RequestType::Other, "default-src"),
    (RequestType::Script, "script-src"),
    (RequestType::Frame, "frame-src"),
    (RequestType::Image, "img-src"),
];

/// Hosts from which `kind` may be loaded, or `None` if that cannot be enumerated, because unknown
/// hosts are allowed.
fn allowed_hosts(store: &Store, page: &str, kind: RequestType) -> Option<BTreeSet<String>> {
    let rules = store.rules();
    let allows = |h: &str| rules.evaluate(page, h, kind).is_none_or(|m| m.action != Action::Block);
    if allows(UNKNOWN_HOST) {
        return None;
    }
    let mut hosts: BTreeSet<String> = rules.destinations(page).filter(|h| allows(h)).map(Into::into).collect();
    // A rule for a subdomain can allow what the site as a whole may not.
    hosts.extend([host::site(page), page].into_iter().filter(|h| allows(h)).map(Into::into));
    let all: Vec<String> = hosts.iter().cloned().collect();
    hosts.retain(|h| !all.iter().any(|o| o != h && host::is_within(h, o)));
    Some(hosts)
}

fn is_covered_by_csp(store: &Store, page: &str, kind: RequestType) -> bool {
    matches!(kind, RequestType::Script | RequestType::InlineScript | RequestType::Frame | RequestType::Image)
        && (kind == RequestType::InlineScript || allowed_hosts(store, page, kind).is_some())
}

fn page_csp(store: &Store, filters: &Filters, page: &str) -> Vec<String> {
    let page_host = host::of_url(page).unwrap_or("");
    let secure = page.starts_with("https:");
    let blocks = |kind| {
        store.rules().evaluate(page_host, page_host, kind).is_some_and(|m| m.action == Action::Block)
    };
    let no_inline = blocks(RequestType::InlineScript);
    let mut directives = Vec::new();
    let mut base = None;
    for (i, (kind, name)) in DIRECTIVES.iter().enumerate() {
        let hosts = allowed_hosts(store, page_host, *kind);
        if i == 0 {
            base = hosts.clone();
        }
        let is_script = *kind == RequestType::Script;
        let same_as_base = i > 0 && hosts == base;
        if (hosts.is_none() && base.is_none() || same_as_base) && !(is_script && no_inline) {
            continue;
        }
        let mut sources = match &hosts {
            None => "*".to_string(),
            Some(hosts) => hosts.iter().map(|h| sources(h, secure)).collect::<Vec<_>>().join(" "),
        };
        // These load nothing from the network.
        sources += " data: blob:";
        if matches!(kind, RequestType::Other) {
            sources += " mediastream: 'unsafe-inline' 'unsafe-eval'";
        }
        if is_script {
            sources += if no_inline { " 'unsafe-eval'" } else { " 'unsafe-inline' 'unsafe-eval'" };
        }
        directives.push(format!("{name} {}", sources.trim_start()));
    }
    let mut policies = Vec::new();
    if !directives.is_empty() {
        policies.push(directives.join("; "));
    }
    if store.switches().is_on("no-remote-fonts", page_host) {
        policies.push("font-src data: blob:".into());
    }
    policies.extend(filters.csp(page));
    policies
}

/// CSP sources for a host with its subdomains, on all ports. Host sources do not extend to
/// WebSockets, so these are listed separately.
fn sources(host: &str, secure: bool) -> String {
    // "http:" also matches "https:", and "ws:" matches "wss:".
    let schemes = if secure { ["https", "wss"] } else { ["http", "ws"] };
    if host::is_ip(host) {
        let host = if host.contains(':') { format!("[{}]", host.trim_matches(['[', ']'])) } else { host.into() };
        return schemes.map(|s| format!("{s}://{host}:*")).join(" ");
    }
    schemes.map(|s| format!("{s}://{host}:* {s}://*.{host}:*")).join(" ")
}

/// A request as the interceptor sees it.
#[derive(Clone, Copy, Debug)]
pub struct Incoming<'a> {
    /// URL of the page shown in the tab.
    pub page: &'a str,
    pub url: &'a str,
    pub method: &'a str,
    pub main_frame: bool,
    /// Lines of the form `Name: value`.
    pub headers: &'a str,
}

impl<'a> Incoming<'a> {
    fn header(&self, name: &str) -> Option<&'a str> {
        self.headers.lines().find_map(|l| {
            let (n, v) = l.split_once(':')?;
            n.trim().eq_ignore_ascii_case(name).then(|| v.trim())
        })
    }

    /// URL (or at least origin) of the document that makes the request.
    fn document(&self) -> &'a str {
        if self.main_frame {
            return self.url;
        }
        ["Referer", "Origin"]
            .iter()
            .filter_map(|h| self.header(h))
            .find(|v| host::of_url(v).is_some_and(|h| !h.is_empty()))
            .unwrap_or(self.page)
    }

    /// Types the request can have, most likely first. See `docs/DESIGN.md` for the measurements
    /// this is based on.
    pub fn kinds(&self) -> Vec<RequestType> {
        use RequestType::*;
        if self.main_frame {
            return vec![Document];
        }
        let accept = self.header("Accept").unwrap_or("*/*");
        let content_type = self.header("Content-Type").unwrap_or("");
        let extension = extension(self.url);
        if content_type.starts_with("text/ping") || self.header("Ping-To").is_some() {
            return vec![Ping];
        }
        if self.header("Sec-Purpose").is_some() {
            return vec![Other];
        }
        if accept.starts_with("text/html") {
            return vec![if self.header("Upgrade-Insecure-Requests").is_some() { Frame } else { Xhr }];
        }
        if accept.starts_with("image/") {
            return vec![Image];
        }
        if accept.starts_with("text/css") {
            return vec![Stylesheet];
        }
        if accept != "*/*" {
            // Set by a script, or an event source.
            return vec![Xhr];
        }
        if self.header("Range").is_some() && self.header("Accept-Encoding").is_some_and(|v| v.starts_with("identity")) {
            return vec![Media];
        }
        if !self.method.eq_ignore_ascii_case("get") {
            // Beacons look like other requests with content.
            return if self.method.eq_ignore_ascii_case("post") { vec![Xhr, Ping] } else { vec![Xhr] };
        }
        let cors = self.header("Origin").is_some();
        match extension.as_str() {
            "js" | "mjs" => vec![Script, Xhr],
            "woff" | "woff2" | "ttf" | "otf" | "eot" if cors || !self.is_third_party() => vec![Font],
            "json" | "wasm" | "m3u8" | "mpd" | "ts" | "m4s" | "mp4" | "webm" => vec![Xhr],
            "vtt" => vec![Media, Xhr],
            _ => vec![Xhr, Script, Font],
        }
    }

    fn is_third_party(&self) -> bool {
        let of = |url| host::of_url(url).unwrap_or("");
        host::is_third_party(of(self.document()), of(self.url))
    }
}

/// Extension of the file name in a URL, in lower case.
fn extension(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or("");
    let name = path.split_once("://").map_or(path, |(_, r)| r).split_once('/').map_or("", |(_, p)| p);
    let name = name.rsplit('/').next().unwrap_or("");
    name.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_ascii_lowercase())
}

/// Why a request was blocked or explicitly allowed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    Trusted(String),
    Rule(String),
    Filter(FilterMatch),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub block: bool,
    pub kind: RequestType,
    pub reason: Option<Reason>,
    pub replacement: Option<Replacement>,
    /// For pages: URL to load instead, without tracking parameters.
    pub rewritten: Option<String>,
}

pub fn check(store: &Store, filters: &Filters, request: &Incoming) -> Answer {
    let kinds = request.kinds();
    check_as(store, filters, request, &kinds)
}

/// Whether a page may open `url` in a new tab.
pub fn check_popup(store: &Store, filters: &Filters, opener: &str, url: &str) -> Answer {
    let request = Incoming { page: opener, url, method: "get", main_frame: false, headers: "" };
    check_as(store, filters, &request, &[RequestType::Popup])
}

fn check_as(store: &Store, filters: &Filters, request: &Incoming, kinds: &[RequestType]) -> Answer {
    let page = if request.main_frame { request.url } else { request.page };
    let page_host = host::of_url(page).unwrap_or("");
    let likely = kinds[0];
    let mut answer = Answer { block: false, kind: likely, reason: None, replacement: None, rewritten: None };
    let mut open = Vec::with_capacity(kinds.len());
    let mut blocked: Vec<(RequestType, Match)> = Vec::new();
    for &kind in kinds {
        match store.decide(page, request.url, kind) {
            Decision::Trusted(d) => {
                answer.reason = Some(Reason::Trusted(d));
                return answer;
            }
            Decision::Rule(m) if m.action == Action::Block => blocked.push((kind, m)),
            Decision::Rule(m) => {
                answer.kind = kind;
                answer.reason = Some(Reason::Rule(m.rule));
                return answer;
            }
            Decision::Lists(_) => open.push(kind),
        }
    }
    // A rule for only some of the possible types: if it is not the most likely one, the policy of
    // the page takes care of it. If it cannot, rather block too much.
    let decisive = blocked.into_iter().find(|(kind, _)| {
        *kind == likely || open.is_empty() || !is_covered_by_csp(store, page_host, *kind)
    });
    if let Some((kind, m)) = decisive {
        answer.block = true;
        answer.kind = kind;
        answer.reason = Some(Reason::Rule(m.rule));
        return answer;
    }
    let mut v = filters.check(request.document(), request.url, &open, request.method);
    if request.main_frame && store.switches().is_on("no-strict-blocking", page_host) {
        v.block = false;
    }
    answer.block = v.block;
    answer.reason = v.filter.map(Reason::Filter);
    answer.replacement = v.replacement.filter(|_| v.block);
    answer.rewritten = v.rewritten.filter(|_| request.main_frame && request.method.eq_ignore_ascii_case("get"));
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filters::Source;
    use RequestType::*;

    fn store(rules: &str) -> Store {
        let mut s = Store::new("00000000000000aa");
        s.set_rules_text(rules, 0).unwrap();
        s
    }

    fn filters(text: &str) -> Filters {
        Filters::compile(&[Source { id: "a", title: "A", text, trusted: false }])
    }

    const PAGE: &str = "https://www.page.example/x";
    const HTML: &str = "Accept: text/html,application/xhtml+xml\n";

    fn csp(rules: &str) -> String {
        plan(&store(rules), &filters(""), PAGE).csp.join(" | ")
    }

    fn get<'a>(url: &'a str, headers: &'a str) -> Incoming<'a> {
        Incoming { page: PAGE, url, method: "GET", main_frame: false, headers }
    }

    #[test]
    fn default_plan() {
        let p = plan(&store(""), &filters(""), PAGE);
        assert_eq!((p.host.as_str(), p.site.as_str()), ("www.page.example", "page.example"));
        assert!(p.javascript && !p.third_party_cookies && p.csp.is_empty() && p.container.is_empty());
        assert_eq!((p.cookies.as_str(), p.storage.as_str()), ("session", "session"));
        assert!(!plan(&store("no-scripting: page.example true"), &filters(""), PAGE).javascript);
    }

    #[test]
    fn trust_switches_filtering_off_but_not_cookie_settings() {
        let mut s = store("no-scripting: * true\ncookies: * block\n* * 3p block");
        s.apply(&[crate::store::Change::new(crate::store::TRUSTED, "page.example", true)], 1).unwrap();
        let p = plan(&s, &filters("||page.example^$csp=script-src 'none'"), PAGE);
        assert!(p.javascript && p.csp.is_empty() && p.trusted.is_some());
        assert_eq!(p.cookies, "block");
        assert!(!check(&s, &filters("||ads.example^"), &get("https://ads.example/x.js", "")).block);
    }

    #[test]
    fn script_policy() {
        assert_eq!(
            csp("* * 3p-script block"),
            "script-src https://page.example:* https://*.page.example:* wss://page.example:* wss://*.page.example:* \
             data: blob: 'unsafe-inline' 'unsafe-eval'"
        );
        let p = csp("* * 3p-script block\npage.example cdn.example * noop\nother.example b.example * noop");
        assert!(p.contains(" https://*.cdn.example:* ") || p.contains("https://cdn.example:*"), "{p}");
        assert!(!p.contains("b.example"));
        assert!(csp("* * 3p-script block\npage.example * 3p-script noop").is_empty());
        assert_eq!(csp("* * inline-script block"), "script-src * data: blob: 'unsafe-eval'");
        // Both parties blocked: nothing but data and blob.
        assert_eq!(csp("* * 3p-script block\n* * 1p-script block"), "script-src data: blob: 'unsafe-inline' 'unsafe-eval'");
        // Not expressible, left to the interceptor.
        assert!(csp("* * 1p-script block").is_empty());
    }

    #[test]
    fn everything_third_party() {
        let p = csp("* * 3p block\n* * 3p-script noop");
        assert!(p.starts_with("default-src https://page.example:*"), "{p}");
        assert!(p.contains("; script-src * data: blob: 'unsafe-inline' 'unsafe-eval'"), "{p}");
        assert!(!p.contains("img-src"));
        let p = csp("* * 3p block\n* * 3p-frame allow");
        assert!(p.contains("; frame-src * data: blob:"), "{p}");
        assert!(csp("* * 3p-frame block").starts_with("frame-src https://page.example"));
        assert_eq!(csp("* * image block"), "img-src data: blob:");
        assert_eq!(csp("no-remote-fonts: * true"), "font-src data: blob:");
    }

    #[test]
    fn insecure_pages_and_addresses() {
        let s = store("* * 3p-script block");
        let of = |page: &str| plan(&s, &filters(""), page).csp.join("");
        assert!(of("http://page.example/").starts_with("script-src http://page.example:* http://*.page.example:* ws://"));
        assert!(of("http://192.0.2.1:8080/").starts_with("script-src http://192.0.2.1:* ws://192.0.2.1:* data:"));
        assert!(of("http://[2001:db8::1]/").contains("http://[2001:db8::1]:* "));
    }

    /// Headers are those of the measurements on Android 13 and 17.
    #[test]
    fn recognises_types() {
        let kinds = |url: &str, h: &str| get(url, h).kinds();
        let u = "https://b.example/x";
        assert_eq!(kinds(u, &format!("{HTML}Upgrade-Insecure-Requests: 1")), [Frame]);
        assert_eq!(kinds(u, "Accept: image/avif,image/webp,*/*;q=0.8"), [Image]);
        assert_eq!(kinds(u, "Accept: text/css,*/*;q=0.1"), [Stylesheet]);
        assert_eq!(kinds(u, "accept: text/event-stream"), [Xhr]);
        assert_eq!(kinds(u, "Accept: */*\nAccept-Encoding: identity;q=1, *;q=0\nRange: bytes=0-"), [Media]);
        assert_eq!(kinds(u, "Accept: */*\nContent-Type: text/ping"), [Ping]);
        assert_eq!(kinds(u, &format!("{HTML}Upgrade-Insecure-Requests: 1\nSec-Purpose: prefetch")), [Other]);
        assert_eq!(kinds("https://b.example/a.min.JS?x=/a.png", "Accept: */*"), [Script, Xhr]);
        assert_eq!(kinds("https://b.example/f.woff2", "Accept: */*\nOrigin: https://a.example"), [Font]);
        assert_eq!(kinds("https://b.example.js/", "Accept: */*"), [Xhr, Script, Font]);
        let post = Incoming { method: "POST", ..get(u, "Accept: */*") };
        assert_eq!(post.kinds(), [Xhr, Ping]);
    }

    #[test]
    fn document_is_the_frame() {
        let f = filters("||ads.example^$domain=frame.example\n||frame.example/own^$third-party");
        let s = store("");
        let from_frame = "Accept: image/webp\nReferer: https://frame.example/";
        assert!(check(&s, &f, &get("https://ads.example/x", from_frame)).block);
        assert!(!check(&s, &f, &get("https://ads.example/x", "Accept: image/webp")).block);
        assert!(!check(&s, &f, &get("https://frame.example/own", from_frame)).block);
        // Rules belong to the page, also in its frames.
        let s = store("page.example ads.example * block");
        let a = check(&s, &filters(""), &get("https://ads.example/x", from_frame));
        assert!(a.block);
        assert_eq!(a.reason, Some(Reason::Rule("page.example ads.example * block".into())));
    }

    #[test]
    fn uncertain_types() {
        let none = filters("");
        let blocked = |rules: &str, url: &str| check(&store(rules), &none, &get(url, "Accept: */*")).block;
        // Looks like a script: blocked right away. Otherwise the policy does it.
        assert!(blocked("* * 3p-script block", "https://b.example/x.js"));
        assert!(!blocked("* * 3p-script block", "https://b.example/x"));
        assert!(!blocked("* * 3p-script block", "https://page.example/x.js"));
        // No policy possible: blocked as well.
        assert!(blocked("* * 1p-script block", "https://page.example/x"));
        assert!(!blocked("* * 1p-script block", "https://b.example/x"));
        assert!(blocked("* * 3p block", "https://b.example/x"));
        assert!(!blocked("* * 3p block\n* b.example * noop", "https://b.example/x"));
        // Blocked by the lists as one of the types that remain.
        let f = filters("||b.example^$script\n||c.example^$xhr");
        let s = store("");
        assert!(check(&s, &f, &get("https://b.example/x", "")).block);
        assert!(!check(&s, &f, &get("https://c.example/x.css", "Accept: text/css")).block);
    }

    #[test]
    fn pages() {
        let f = filters("||bad.example^\n*$removeparam=utm_source");
        let s = store("no-strict-blocking: ok.bad.example true\n* never.example * block");
        let open = |url: &str| check(&s, &f, &Incoming { page: "", url, method: "GET", main_frame: true, headers: HTML });
        assert!(open("https://bad.example/").block);
        assert!(!open("https://ok.bad.example/").block);
        // As in uBO, dynamic rules do not apply to pages themselves.
        assert!(!open("https://never.example/").block);
        assert_eq!(open("https://x.example/?a=1&utm_source=y").rewritten.as_deref(), Some("https://x.example/?a=1"));
        let post = Incoming { page: "", url: "https://x.example/?utm_source=y", method: "POST", main_frame: true, headers: "" };
        assert_eq!(check(&s, &f, &post).rewritten, None);
    }

    #[test]
    fn popups() {
        let f = filters("||pop.example^$popup\n||ads.example^");
        assert!(check_popup(&store(""), &f, PAGE, "https://pop.example/").block);
        assert!(!check_popup(&store(""), &f, PAGE, "https://fine.example/").block);
    }
}
