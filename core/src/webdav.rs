//! A directory on a WebDAV server, as far as synchronisation needs it, and the requests that it has
//! in common with calendars and address books.

use crate::host;
use crate::storage::{Http, HttpRequest, HttpResponse, LIMIT, Result, Storage, StorageError};
use crate::sync::RemoteFile;
use base64::{Engine as _, prelude::BASE64_STANDARD};
use std::fmt;

const PROPFIND: &str = r#"<?xml version="1.0" encoding="utf-8"?><propfind xmlns="DAV:"><prop><resourcetype/><getetag/><getlastmodified/><getcontentlength/></prop></propfind>"#;
const MAX_REDIRECTS: usize = 3;

pub const XML: (&str, &str) = ("Content-Type", "application/xml; charset=utf-8");

pub struct WebDav<'a> {
    http: &'a dyn Http,
    /// Ends with a slash.
    pub directory: String,
    authorization: String,
}

impl fmt::Debug for WebDav<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WebDav({})", self.directory)
    }
}

/// Scheme, host and port.
pub fn origin(url: &str) -> &str {
    let start = url.find("://").map_or(0, |i| i + 3);
    &url[..url[start..].find('/').map_or(url.len(), |i| start + i)]
}

/// The part after the origin.
pub fn path(url: &str) -> &str {
    &url[origin(url).len()..]
}

fn is_local(url: &str) -> bool {
    ["http://localhost:", "http://127.0.0.1:"].iter().any(|p| url.starts_with(p))
}

/// Resolves a reference like those in `Location` headers and listings.
pub fn resolve(base: &str, target: &str) -> String {
    if target.contains("://") {
        target.into()
    } else if let Some(rest) = target.strip_prefix("//") {
        format!("{}//{rest}", &base[..base.find("//").unwrap_or(0)])
    } else if target.starts_with('/') {
        format!("{}{target}", origin(base))
    } else {
        format!("{}{target}", &base[..=base.rfind('/').unwrap_or(0)])
    }
}

/// Whether the password for one address may be sent to another: the same server, or another one of
/// the same domain.
fn is_related(from: &str, to: &str) -> bool {
    // Programs disagree about the server in `https://a.example\@b.example/`.
    let server = to.split_once("://").map_or("", |(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or(""));
    if server.contains('@') || to.contains(|c: char| c == '\\' || c.is_control() || c.is_whitespace()) {
        return false;
    }
    let host = |url| host::of_url(url).unwrap_or("");
    origin(from) == origin(to)
        || (from.starts_with("https://") && to.starts_with("https://") && !host(from).is_empty() && host::site(host(from)) == host::site(host(to)))
}

/// What users enter, as an address that ends with a slash.
fn normalized(entered: &str) -> Result<String> {
    let bad = |why: &str| Err(StorageError::Address(why.into()));
    let entered = entered.trim();
    let with_scheme = if entered.contains("://") { entered.to_string() } else { format!("https://{entered}") };
    // Basic authentication sends the password as it is.
    if !with_scheme.starts_with("https://") && !is_local(&with_scheme) {
        return bad("the address has to start with https://");
    }
    let server = origin(&with_scheme);
    if server.contains('@') {
        return bad("the user name does not belong into the address");
    }
    if host::of_url(server).is_none_or(str::is_empty) || server.contains(|c: char| c.is_whitespace()) || with_scheme.contains(['?', '#']) {
        return bad("the address is not valid");
    }
    let mut url = server.to_ascii_lowercase();
    let bytes = path(&with_scheme).trim_end_matches('/').as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        let is_escape = *b == b'%' && bytes.get(i + 1..i + 3).is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit));
        if b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(b) || is_escape {
            url.push(*b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url.push('/');
    Ok(url)
}

/// The directory above, or `None` at the top. Both end with a slash.
fn parent(directory: &str) -> Option<&str> {
    let inner = directory.trim_end_matches('/');
    let end = inner.rfind('/')?;
    (end >= origin(directory).len()).then(|| &directory[..=end])
}

impl<'a> WebDav<'a> {
    pub fn new(http: &'a dyn Http, url: &str, user: &str, password: &str) -> Result<Self> {
        if user.contains(':') {
            return Err(StorageError::Address("the user name must not contain a colon".into()));
        }
        Ok(Self {
            http,
            directory: normalized(url)?,
            authorization: format!("Basic {}", BASE64_STANDARD.encode(format!("{user}:{password}"))),
        })
    }

    /// Sends a request to any address that belongs to the account.
    pub fn request(&self, method: &'static str, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<HttpResponse> {
        self.request_from(method, url, headers, body).map(|(r, _)| r)
    }

    /// Also returns the address that has answered.
    pub fn request_from(&self, method: &'static str, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<(HttpResponse, String)> {
        if !is_related(&self.directory, url) {
            return Err(StorageError::Address(format!("the server refers to another one. If you trust it, enter this address: {url}")));
        }
        let mut request = HttpRequest {
            method,
            url: url.into(),
            // Some servers show browsers a website instead.
            headers: vec![("Authorization".into(), self.authorization.clone()), ("User-Agent".into(), "browser-sync/1".into())],
            body: body.to_vec(),
            limit: LIMIT,
        };
        request.headers.extend(headers.iter().map(|(n, v)| (n.to_string(), v.to_string())));
        for _ in 0..=MAX_REDIRECTS {
            let response = self.http.send(&request).map_err(StorageError::Network)?;
            let what = || format!("{method} {}", path(&request.url));
            match response.status {
                301 | 302 | 303 | 307 | 308 => {
                    let target = response.header("Location").ok_or(StorageError::NotWebDav)?;
                    let target = resolve(&request.url, target);
                    // The password is only for this server.
                    if !is_related(&self.directory, &target) {
                        return Err(StorageError::Address(format!("the server redirects to another one. If you trust it, enter this address: {target}")));
                    }
                    request.url = target;
                }
                200..=299 => return Ok((response, request.url)),
                401 => {
                    let methods: Vec<String> = response.headers.iter().filter(|(n, _)| n.eq_ignore_ascii_case("WWW-Authenticate")).map(|(_, v)| v.to_ascii_lowercase()).collect();
                    let basic = methods.is_empty() || methods.iter().any(|m| m.contains("basic"));
                    return Err(if basic { StorageError::Login } else { StorageError::LoginMethod });
                }
                403 => return Err(StorageError::Refused(what())),
                404 | 410 => return Err(StorageError::NotFound(what())),
                412 => return Err(StorageError::Exists),
                507 => return Err(StorageError::Full),
                405 | 501 if method == "PROPFIND" => return Err(StorageError::NotWebDav),
                status => return Err(StorageError::Status(what(), status)),
            }
        }
        Err(StorageError::NotWebDav)
    }

    fn url(&self, name: &str) -> String {
        format!("{}{name}", self.directory)
    }

    pub fn write(&self, name: &str, mime: &str, content: &[u8], new: bool) -> Result<()> {
        let mut headers = vec![("Content-Type", mime)];
        if new {
            headers.push(("If-None-Match", "*"));
        }
        self.request("PUT", &self.url(name), &headers, content).map(drop)
    }

    /// Whether there is something at an address. If the server does not tell, assumes so.
    fn exists(&self, url: &str) -> Result<bool> {
        match self.request("PROPFIND", url, &[("Depth", "0"), XML], PROPFIND.as_bytes()) {
            Err(StorageError::NotFound(_)) => Ok(false),
            Err(e @ (StorageError::Network(_) | StorageError::Login | StorageError::LoginMethod)) => Err(e),
            _ => Ok(true),
        }
    }

    fn create_directory(&self, url: &str) -> Result<()> {
        match self.request("MKCOL", url, &[], b"") {
            // Another device may have been faster. These mean that it exists, and servers differ.
            Ok(_) | Err(StorageError::Status(_, 405 | 406 | 423)) => Ok(()),
            Err(e @ (StorageError::Network(_) | StorageError::Login)) => Err(e),
            Err(e) => match self.exists(url) {
                Ok(true) => Ok(()),
                _ => Err(e),
            },
        }
    }
}

impl Storage for WebDav<'_> {
    fn list(&self) -> Result<Vec<RemoteFile>> {
        let response = self.request("PROPFIND", &self.directory, &[("Depth", "1"), XML], PROPFIND.as_bytes())?;
        if response.status != 207 {
            return Err(StorageError::NotWebDav);
        }
        let text = String::from_utf8_lossy(&response.body);
        // A server that notices too late that there is nothing.
        if text.contains("Sabre\\DAV\\Exception\\NotFound") {
            return Err(StorageError::NotFound(path(&self.directory).into()));
        }
        parse_listing(&text)
    }

    fn get(&self, name: &str) -> Result<Vec<u8>> {
        // Without this, proxies may answer with an old version.
        Ok(self.request("GET", &self.url(name), &[("Cache-Control", "no-cache")], b"")?.body)
    }

    fn put(&self, name: &str, content: &[u8]) -> Result<()> {
        self.write(name, "application/octet-stream", content, false)
    }

    fn put_new(&self, name: &str, content: &[u8]) -> Result<()> {
        self.write(name, "application/octet-stream", content, true)
    }

    fn delete(&self, name: &str) -> Result<()> {
        match self.request("DELETE", &self.url(name), &[], b"") {
            Ok(_) | Err(StorageError::NotFound(_)) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Also creates the directories above.
    fn prepare(&self) -> Result<()> {
        let mut missing = vec![self.directory.as_str()];
        while let Some(above) = parent(missing[missing.len() - 1]) {
            // The top always exists.
            if parent(above).is_none() || self.exists(above)? {
                break;
            }
            missing.push(above);
        }
        missing.iter().rev().filter(|d| parent(d).is_some()).try_for_each(|d| self.create_directory(d))
    }
}

/// An entry of a listing.
pub struct Listed<'a, 'input> {
    pub href: String,
    node: roxmltree::Node<'a, 'input>,
}

pub const DAV: &str = "DAV:";

impl<'a, 'input> Listed<'a, 'input> {
    pub fn find(&self, namespace: &str, name: &str) -> Option<roxmltree::Node<'a, 'input>> {
        self.node.descendants().find(|n| n.tag_name().name() == name && n.tag_name().namespace() == Some(namespace))
    }

    pub fn text(&self, name: &str) -> Option<&'a str> {
        self.find(DAV, name).and_then(|n| n.text()).map(str::trim).filter(|t| !t.is_empty())
    }
}

/// Calls `f` for every entry of a listing.
pub fn for_each_listed(xml: &str, mut f: impl FnMut(&Listed)) -> Result<()> {
    let document = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}').trim_start()).map_err(|_| StorageError::NotWebDav)?;
    let is = |n: &roxmltree::Node, name: &str| n.tag_name().name() == name && n.tag_name().namespace() == Some(DAV);
    let root = document.root_element();
    if !is(&root, "multistatus") {
        return Err(StorageError::NotWebDav);
    }
    for node in root.children().filter(|n| is(n, "response")) {
        let href = node.children().find(|n| is(n, "href")).and_then(|n| n.text()).unwrap_or("").trim().to_string();
        f(&Listed { href, node });
    }
    Ok(())
}

fn parse_listing(xml: &str) -> Result<Vec<RemoteFile>> {
    let mut files = Vec::new();
    for_each_listed(xml, |entry| {
        let name = percent_decode(entry.href.rsplit('/').next().unwrap_or(""));
        if name.is_empty() || entry.find(DAV, "collection").is_some() {
            return;
        }
        let tag = match entry.text("getetag") {
            Some(etag) => etag.to_string(),
            None => format!("{} {}", entry.text("getlastmodified").unwrap_or(""), entry.text("getcontentlength").unwrap_or("")),
        };
        files.push(RemoteFile { name, tag });
    })?;
    Ok(files)
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| bytes.get(i + 1..i + 3)).flatten();
        match hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()) {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeMap, BTreeSet, VecDeque};

    /// Answers prepared responses and records the requests.
    #[derive(Default)]
    struct Script(RefCell<VecDeque<HttpResponse>>, RefCell<Vec<HttpRequest>>);

    impl Http for Script {
        fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
            self.1.borrow_mut().push(request.clone());
            self.0.borrow_mut().pop_front().ok_or("offline".into())
        }
    }

    fn script(responses: &[(u16, &str, &str)]) -> Script {
        let r = responses.iter().map(|(status, location, body)| HttpResponse {
            status: *status,
            headers: if location.is_empty() { Vec::new() } else { vec![("location".into(), location.to_string())] },
            body: body.as_bytes().to_vec(),
        });
        Script(RefCell::new(r.collect()), RefCell::default())
    }

    /// A simulated server with directories, calendars and address books.
    #[derive(Default)]
    pub struct Server {
        /// By path.
        pub files: RefCell<BTreeMap<String, (u64, Vec<u8>)>>,
        /// Paths with a slash at the end, with what they are.
        pub directories: RefCell<BTreeMap<String, &'static str>>,
        pub version: Cell<u64>,
        /// Refuses conditions, as some servers do.
        pub simple: bool,
        /// Status for attempts to make a calendar or address book.
        pub no_new: Option<u16>,
        /// Files that are not listed yet.
        pub hidden: RefCell<BTreeSet<String>>,
        /// Changes what is written.
        pub rewrite: Option<fn(&str) -> String>,
    }

    /// Only the top of the server exists in the beginning.
    pub const URL: &str = "https://dav.example/files/me/sync";

    impl Server {
        fn is_directory(&self, path: &str) -> bool {
            path == "/" || self.directories.borrow().contains_key(path)
        }

        fn names(&self) -> Vec<String> {
            self.files.borrow().keys().map(|k| k.rsplit('/').next().unwrap().to_string()).collect()
        }
    }

    impl Http for Server {
        fn send(&self, r: &HttpRequest) -> Result<HttpResponse, String> {
            let answer = |status: u16, body: String| Ok(HttpResponse { status, headers: Vec::new(), body: body.into_bytes() });
            let status = |status| answer(status, String::new());
            assert!(r.headers.contains(&("Authorization".into(), "Basic dTpw".into())), "{r:?}");
            let path = path(&r.url).to_string();
            let above = &path[..=path.trim_end_matches('/').rfind('/').unwrap_or(0)];
            let header = |name: &str| r.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
            let body = String::from_utf8_lossy(&r.body).into_owned();
            match r.method {
                "MKCOL" | "MKCALENDAR" => {
                    let kind = match (r.method, body.contains(":addressbook/")) {
                        ("MKCALENDAR", _) => "calendar",
                        (_, true) => "addressbook",
                        _ => "",
                    };
                    if let (Some(s), false) = (self.no_new, kind.is_empty()) {
                        return status(s);
                    }
                    if path == "/" {
                        // Not "exists already", as one would expect.
                        return status(403);
                    }
                    if self.is_directory(&path) {
                        return status(405);
                    }
                    if !self.is_directory(above) {
                        return status(409);
                    }
                    self.directories.borrow_mut().insert(path, kind);
                    status(201)
                }
                "PROPFIND" => {
                    if !self.is_directory(&path) {
                        return status(404);
                    }
                    let mut xml = String::from(r#"<d:multistatus xmlns:d="DAV:" xmlns:cal="urn:ietf:params:xml:ns:caldav" xmlns:card="urn:ietf:params:xml:ns:carddav">"#);
                    let directory = |path: &str, kind: &str| {
                        let kind = match kind {
                            "calendar" => "<cal:calendar/>",
                            "addressbook" => "<card:addressbook/>",
                            _ => "",
                        };
                        format!(
                            r#"<d:response><d:href>{path}</d:href><d:propstat><d:prop><d:resourcetype><d:collection/>{kind}</d:resourcetype>
                            <d:displayname>Name of {path}</d:displayname><d:current-user-principal><d:href>/principals/me/</d:href></d:current-user-principal>{}</d:prop></d:propstat></d:response>"#,
                            if path == "/principals/me/" { "<cal:calendar-home-set><d:href>/home/</d:href></cal:calendar-home-set><card:addressbook-home-set><d:href>/home/</d:href></card:addressbook-home-set>" } else { "" }
                        )
                    };
                    let directories = self.directories.borrow();
                    xml += &directory(&path, directories.get(&path).unwrap_or(&""));
                    if header("Depth") == Some("1") {
                        let inside = |p: &str| p.strip_prefix(path.as_str()).is_some_and(|n| !n.is_empty() && !n.trim_end_matches('/').contains('/'));
                        for (p, kind) in directories.iter().filter(|(p, _)| inside(p)) {
                            xml += &directory(p, kind);
                        }
                        for (p, (v, _)) in self.files.borrow().iter().filter(|(p, _)| inside(p) && !self.hidden.borrow().contains(*p)) {
                            xml += &format!(r#"<d:response><d:href>{p}</d:href><d:propstat><d:prop><d:resourcetype/><d:getetag>"{v}"</d:getetag></d:prop></d:propstat></d:response>"#);
                        }
                    }
                    answer(207, xml + "</d:multistatus>")
                }
                "GET" => match self.files.borrow().get(&path) {
                    Some((_, data)) => Ok(HttpResponse { status: 200, headers: Vec::new(), body: data.clone() }),
                    None => status(404),
                },
                "PUT" => {
                    if !self.is_directory(above) {
                        return status(409);
                    }
                    let condition = header("If-None-Match").is_some();
                    if condition && (self.simple || self.files.borrow().contains_key(&path)) {
                        return status(412);
                    }
                    self.version.set(self.version.get() + 1);
                    let content = self.rewrite.map_or_else(|| r.body.clone(), |f| f(&body).into_bytes());
                    self.files.borrow_mut().insert(path, (self.version.get(), content));
                    status(201)
                }
                "DELETE" => status(if self.files.borrow_mut().remove(&path).is_some() { 204 } else { 404 }),
                _ => status(501),
            }
        }
    }

    #[test]
    fn addresses() {
        let s = Script::default();
        let new = |url: &str| WebDav::new(&s, url, "u", "p").map(|d| d.directory);
        for (entered, used) in [
            (" https://dav.example/a ", "https://dav.example/a/"),
            ("http://localhost:80//", "http://localhost:80/"),
            ("DAV.example", "https://dav.example/"),
            ("dav.example:8443/My Files/ä%20b%", "https://dav.example:8443/My%20Files/%C3%A4%20b%25/"),
        ] {
            assert_eq!(new(entered), Ok(used.into()));
        }
        for bad in ["http://dav.example/", "ftp://x/", "https://u:p@dav.example/", "https://dav.example/?a", "http://localhost.evil.example/", "", "a b", "https:///x"] {
            assert!(matches!(new(bad), Err(StorageError::Address(_))), "{bad}");
        }
        assert!(WebDav::new(&s, URL, "a:b", "p").is_err());
        assert_eq!(parent("https://h.example/a/b/"), Some("https://h.example/a/"));
        assert_eq!(parent("https://h.example/a/"), Some("https://h.example/"));
        assert_eq!(parent("https://h.example/"), None);
        for (target, result) in [("/x", "https://h.example/x"), ("//o.example/x", "https://o.example/x"), ("x", "https://h.example/a/x"), ("http://z/", "http://z/")] {
            assert_eq!(resolve("https://h.example/a/b", target), result);
        }
    }

    #[test]
    fn password_stays_with_the_server() {
        let from = "https://dav.example.org/a/";
        for to in ["https://dav.example.org/b", "https://other.example.org/", "https://dav.example.org/@x?y=a@b"] {
            assert!(is_related(from, to), "{to}");
        }
        for to in [
            "https://evil.example/",
            "http://dav.example.org/",
            "https://dav.example.org\\@evil.example/",
            "https://dav.example.org@evil.example/",
            "https://dav.example.org:x@evil.example/",
            "https://dav.example.org/\\evil.example",
            "https://dav.example.org\t/",
            "https://evil.example/https://dav.example.org/",
            "https://evil.example?https://dav.example.org/",
            "//dav.example.org/",
        ] {
            assert!(!is_related(from, to), "{to}");
        }
    }

    #[test]
    fn file_operations() {
        for simple in [false, true] {
            let server = Server { simple, ..Server::default() };
            let dav = WebDav::new(&server, URL, "u", "p").unwrap();
            assert!(matches!(dav.list(), Err(StorageError::NotFound(_))));
            // Three directories are missing.
            dav.prepare().unwrap();
            dav.prepare().unwrap();
            assert_eq!(server.directories.borrow().len(), 3);
            assert_eq!(dav.list(), Ok(vec![]));
            dav.create("a.bin", b"1").unwrap();
            assert_eq!(dav.create("a.bin", b"2"), Err(StorageError::Exists));
            let before = dav.list().unwrap();
            dav.put("a.bin", b"3").unwrap();
            let after = dav.list().unwrap();
            assert!(before[0].name == "a.bin" && before[0].name == after[0].name && before[0].tag != after[0].tag);
            assert_eq!(dav.get("a.bin"), Ok(b"3".to_vec()));
            dav.delete("a.bin").unwrap();
            dav.delete("a.bin").unwrap();
            assert!(matches!(dav.get("a.bin"), Err(StorageError::NotFound(_))));
            assert!(server.names().is_empty());
        }
    }

    #[test]
    fn redirects_stay_with_the_provider() {
        let s = script(&[(301, "/other/sync/", ""), (200, "", "x")]);
        assert_eq!(WebDav::new(&s, URL, "u", "p").unwrap().get("f"), Ok(b"x".to_vec()));
        assert_eq!(s.1.borrow()[1].url, "https://dav.example/other/sync/");
        let s = script(&[(301, "https://files.dav.example/f", ""), (200, "", "x")]);
        assert_eq!(WebDav::new(&s, URL, "u", "p").unwrap().get("f"), Ok(b"x".to_vec()));
        for target in ["https://evil.example/", "http://dav.example/sync/", "https://dav.example.evil.example/", "//evil.example/"] {
            let s = script(&[(302, target, ""), (200, "", "x")]);
            let r = WebDav::new(&s, URL, "u", "p").unwrap().get("f");
            assert!(matches!(r, Err(StorageError::Address(_))), "{target}");
            assert_eq!(s.1.borrow().len(), 1);
        }
        let endless: Vec<_> = (0..9).map(|_| (302, "/x", "")).collect();
        assert_eq!(WebDav::new(&script(&endless), URL, "u", "p").unwrap().get("f"), Err(StorageError::NotWebDav));
    }

    #[test]
    fn errors() {
        let error = |status| WebDav::new(&script(&[(status, "", "<html>")]), URL, "u", "p").unwrap().list().unwrap_err();
        assert_eq!(error(401), StorageError::Login);
        assert_eq!(error(403), StorageError::Refused("PROPFIND /files/me/sync/".into()));
        assert_eq!(error(200), StorageError::NotWebDav);
        assert_eq!(error(207), StorageError::NotWebDav);
        assert_eq!(error(405), StorageError::NotWebDav);
        assert_eq!(error(500).to_string(), "the server answered with status 500 (PROPFIND /files/me/sync/)");
        assert_eq!(WebDav::new(&script(&[]), URL, "u", "p").unwrap().list(), Err(StorageError::Network("offline".into())));
        let digest = Script::default();
        digest.0.borrow_mut().push_back(HttpResponse { status: 401, headers: vec![("WWW-Authenticate".into(), "Digest realm=x".into())], body: Vec::new() });
        assert_eq!(WebDav::new(&digest, URL, "u", "p").unwrap().list(), Err(StorageError::LoginMethod));
    }

    #[test]
    fn listings_of_different_servers() {
        // Default namespace, absolute and encoded URLs, missing properties reported separately.
        let xml = r#"<?xml version="1.0"?>
          <multistatus xmlns="DAV:">
            <response><href>https://dav.example/My%20Files/</href><propstat><prop><resourcetype><collection/></resourcetype></prop></propstat></response>
            <response><href>https://dav.example/My%20Files/a%20b.bin</href>
              <propstat><prop><resourcetype/><getlastmodified>Mon, 01 Jan 2024 00:00:00 GMT</getlastmodified><getcontentlength>12</getcontentlength></prop><status>HTTP/1.1 200 OK</status></propstat>
              <propstat><prop><getetag/></prop><status>HTTP/1.1 404 Not Found</status></propstat></response>
            <response><href>/My%20Files/sub/</href><propstat><prop><resourcetype><collection/></resourcetype></prop></propstat></response>
          </multistatus>"#;
        let files = parse_listing(xml).unwrap();
        assert_eq!(files, [RemoteFile { name: "a b.bin".into(), tag: "Mon, 01 Jan 2024 00:00:00 GMT 12".into() }]);
        assert_eq!(parse_listing("<html/>"), Err(StorageError::NotWebDav));
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
    }
}
