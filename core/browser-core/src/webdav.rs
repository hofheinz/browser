//! A directory on a WebDAV server, as far as synchronisation needs it. The platform sends the
//! requests.

use crate::sync::RemoteFile;
use base64::{Engine as _, prelude::BASE64_STANDARD};
use std::fmt;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Responses larger than this are an error.
    pub limit: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// Sends requests without following redirects, storing cookies or caching. Errors are for the user.
pub trait Http {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DavError {
    /// The address is not usable, with the reason.
    Address(&'static str),
    /// User name or password refused.
    Login,
    NotFound,
    /// The file exists already.
    Exists,
    /// Storage full.
    Full,
    Status(u16),
    /// The answer is not what a WebDAV server would send.
    NotWebDav,
    Network(String),
}

impl fmt::Display for DavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address(why) => f.write_str(why),
            Self::Login => f.write_str("the server refused the user name or password"),
            Self::NotFound => f.write_str("not found on the server"),
            Self::Exists => f.write_str("the file exists already"),
            Self::Full => f.write_str("the storage on the server is full"),
            Self::Status(s) => write!(f, "the server answered with status {s}"),
            Self::NotWebDav => f.write_str("this address does not belong to a WebDAV directory"),
            Self::Network(e) => write!(f, "no connection: {e}"),
        }
    }
}

impl std::error::Error for DavError {}

const PROPFIND: &str = r#"<?xml version="1.0" encoding="utf-8"?><propfind xmlns="DAV:"><prop><resourcetype/><getetag/><getlastmodified/><getcontentlength/></prop></propfind>"#;
const LIMIT: usize = 64 << 20;
const MAX_REDIRECTS: usize = 3;

pub struct WebDav<'a> {
    http: &'a dyn Http,
    /// Ends with a slash.
    directory: String,
    authorization: String,
}

impl fmt::Debug for WebDav<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WebDav({})", self.directory)
    }
}

fn origin(url: &str) -> &str {
    let start = url.find("://").map_or(0, |i| i + 3);
    &url[..url[start..].find('/').map_or(url.len(), |i| start + i)]
}

impl<'a> WebDav<'a> {
    pub fn new(http: &'a dyn Http, url: &str, user: &str, password: &str) -> Result<Self, DavError> {
        let url = url.trim();
        // Basic authentication sends the password as it is.
        let local = ["http://localhost:", "http://127.0.0.1:"].iter().any(|p| url.starts_with(p));
        if !url.starts_with("https://") && !local {
            return Err(DavError::Address("the address has to start with https://"));
        }
        if url.contains(['?', '#', ' ', '\r', '\n']) || origin(url).contains('@') {
            return Err(DavError::Address("the address is not valid"));
        }
        if user.contains(':') {
            return Err(DavError::Address("the user name must not contain a colon"));
        }
        Ok(Self {
            http,
            directory: format!("{}/", url.trim_end_matches('/')),
            authorization: format!("Basic {}", BASE64_STANDARD.encode(format!("{user}:{password}"))),
        })
    }

    fn request(&self, method: &'static str, name: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<HttpResponse, DavError> {
        let mut request = HttpRequest {
            method,
            url: format!("{}{name}", self.directory),
            headers: vec![("Authorization".into(), self.authorization.clone())],
            body: body.to_vec(),
            limit: LIMIT,
        };
        request.headers.extend(headers.iter().map(|(n, v)| (n.to_string(), v.to_string())));
        for _ in 0..=MAX_REDIRECTS {
            let response = self.http.send(&request).map_err(DavError::Network)?;
            match response.status {
                301 | 302 | 307 | 308 => {
                    let target = response.header("Location").ok_or(DavError::NotWebDav)?;
                    let target = if target.starts_with('/') { format!("{}{target}", origin(&request.url)) } else { target.into() };
                    // The password is only for this server.
                    if origin(&target) != origin(&request.url) {
                        return Err(DavError::Address("the server redirects to another server"));
                    }
                    request.url = target;
                }
                200..=299 => return Ok(response),
                401 | 403 => return Err(DavError::Login),
                404 | 410 => return Err(DavError::NotFound),
                412 => return Err(DavError::Exists),
                507 => return Err(DavError::Full),
                405 | 501 if method == "PROPFIND" => return Err(DavError::NotWebDav),
                status => return Err(DavError::Status(status)),
            }
        }
        Err(DavError::NotWebDav)
    }

    pub fn list(&self) -> Result<Vec<RemoteFile>, DavError> {
        let headers = [("Depth", "1"), ("Content-Type", "application/xml; charset=utf-8")];
        let response = self.request("PROPFIND", "", &headers, PROPFIND.as_bytes())?;
        if response.status != 207 {
            return Err(DavError::NotWebDav);
        }
        parse_listing(std::str::from_utf8(&response.body).map_err(|_| DavError::NotWebDav)?)
    }

    pub fn get(&self, name: &str) -> Result<Vec<u8>, DavError> {
        // Without this, proxies may answer with an old version.
        Ok(self.request("GET", name, &[("Cache-Control", "no-cache")], b"")?.body)
    }

    pub fn put(&self, name: &str, content: &[u8]) -> Result<(), DavError> {
        self.request("PUT", name, &[("Content-Type", "application/octet-stream")], content).map(drop)
    }

    /// Fails with [`DavError::Exists`] if there is such a file, on servers that support this.
    pub fn create(&self, name: &str, content: &[u8]) -> Result<(), DavError> {
        let headers = [("Content-Type", "application/octet-stream"), ("If-None-Match", "*")];
        self.request("PUT", name, &headers, content).map(drop)
    }

    pub fn delete(&self, name: &str) -> Result<(), DavError> {
        match self.request("DELETE", name, &[], b"") {
            Ok(_) | Err(DavError::NotFound) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Creates the directory, but not the ones above it.
    pub fn create_directory(&self) -> Result<(), DavError> {
        match self.request("MKCOL", "", &[], b"") {
            // It exists.
            Ok(_) | Err(DavError::Status(405)) => Ok(()),
            // The directory above does not.
            Err(DavError::Status(409)) => Err(DavError::NotFound),
            Err(e) => Err(e),
        }
    }
}

fn parse_listing(xml: &str) -> Result<Vec<RemoteFile>, DavError> {
    let document = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')).map_err(|_| DavError::NotWebDav)?;
    let is = |n: &roxmltree::Node, name: &str| n.tag_name().name() == name && n.tag_name().namespace() == Some("DAV:");
    let root = document.root_element();
    if !is(&root, "multistatus") {
        return Err(DavError::NotWebDav);
    }
    let mut files = Vec::new();
    for response in root.children().filter(|n| is(n, "response")) {
        let text = |name: &str| {
            response.descendants().find(|n| is(n, name)).and_then(|n| n.text()).map(str::trim).filter(|t| !t.is_empty())
        };
        if response.descendants().any(|n| is(&n, "collection")) {
            continue;
        }
        let Some(href) = text("href") else { continue };
        let name = percent_decode(href.rsplit('/').next().unwrap_or(""));
        if name.is_empty() {
            continue;
        }
        let tag = match text("getetag") {
            Some(etag) => etag.to_string(),
            None => format!("{} {}", text("getlastmodified").unwrap_or(""), text("getcontentlength").unwrap_or("")),
        };
        files.push(RemoteFile { name, tag });
    }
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
    use std::cell::RefCell;
    use std::collections::{BTreeMap, VecDeque};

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

    /// A simulated WebDAV server.
    #[derive(Default)]
    pub struct Server {
        pub files: RefCell<BTreeMap<String, (u64, Vec<u8>)>>,
        pub directory_exists: RefCell<bool>,
        version: RefCell<u64>,
    }

    pub const URL: &str = "https://dav.example/sync";

    impl Http for Server {
        fn send(&self, r: &HttpRequest) -> Result<HttpResponse, String> {
            let status = |status| Ok(HttpResponse { status, ..HttpResponse::default() });
            assert!(r.headers.contains(&("Authorization".into(), "Basic dTpw".into())), "{r:?}");
            let name = r.url.strip_prefix(URL).unwrap().trim_start_matches('/').to_string();
            let mut files = self.files.borrow_mut();
            if r.method == "MKCOL" {
                return status(if self.directory_exists.replace(true) { 405 } else { 201 });
            }
            if !*self.directory_exists.borrow() {
                return status(404);
            }
            match r.method {
                "PROPFIND" => {
                    let mut xml = String::from(r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/sync/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>"#);
                    for (n, (v, _)) in files.iter() {
                        xml += &format!(r#"<d:response><d:href>/sync/{n}</d:href><d:propstat><d:prop><d:resourcetype/><d:getetag>"{v}"</d:getetag></d:prop></d:propstat></d:response>"#);
                    }
                    Ok(HttpResponse { status: 207, headers: Vec::new(), body: (xml + "</d:multistatus>").into_bytes() })
                }
                "GET" => match files.get(&name) {
                    Some((_, data)) => Ok(HttpResponse { status: 200, headers: Vec::new(), body: data.clone() }),
                    None => status(404),
                },
                "PUT" => {
                    if files.contains_key(&name) && r.headers.iter().any(|(n, _)| n == "If-None-Match") {
                        return status(412);
                    }
                    let version = self.version.borrow().wrapping_add(1);
                    self.version.replace(version);
                    files.insert(name, (version, r.body.clone()));
                    status(201)
                }
                "DELETE" => status(if files.remove(&name).is_some() { 204 } else { 404 }),
                _ => status(501),
            }
        }
    }

    #[test]
    fn addresses() {
        let s = Script::default();
        let new = |url: &str| WebDav::new(&s, url, "u", "p").map(|d| d.directory);
        assert_eq!(new(" https://dav.example/a "), Ok("https://dav.example/a/".into()));
        assert_eq!(new("http://localhost:80//"), Ok("http://localhost:80/".into()));
        for bad in ["http://dav.example/", "ftp://x/", "https://u:p@dav.example/", "https://dav.example/?a", "http://localhost.evil.example/"] {
            assert!(matches!(new(bad), Err(DavError::Address(_))), "{bad}");
        }
        assert!(WebDav::new(&s, URL, "a:b", "p").is_err());
    }

    #[test]
    fn file_operations() {
        let server = Server::default();
        let dav = WebDav::new(&server, URL, "u", "p").unwrap();
        assert_eq!(dav.list(), Err(DavError::NotFound));
        dav.create_directory().unwrap();
        dav.create_directory().unwrap();
        assert_eq!(dav.list(), Ok(vec![]));
        dav.create("a.bin", b"1").unwrap();
        assert_eq!(dav.create("a.bin", b"2"), Err(DavError::Exists));
        let before = dav.list().unwrap();
        dav.put("a.bin", b"3").unwrap();
        let after = dav.list().unwrap();
        assert!(before[0].name == "a.bin" && before[0].name == after[0].name && before[0].tag != after[0].tag);
        assert_eq!(dav.get("a.bin"), Ok(b"3".to_vec()));
        dav.delete("a.bin").unwrap();
        dav.delete("a.bin").unwrap();
        assert_eq!(dav.get("a.bin"), Err(DavError::NotFound));
    }

    #[test]
    fn redirects_stay_on_the_server() {
        let s = script(&[(301, "/other/sync/", ""), (200, "", "x")]);
        assert_eq!(WebDav::new(&s, URL, "u", "p").unwrap().get("f"), Ok(b"x".to_vec()));
        assert_eq!(s.1.borrow()[1].url, "https://dav.example/other/sync/");
        for target in ["https://evil.example/", "http://dav.example/sync/", "https://dav.example.evil.example/", "//evil.example/"] {
            let s = script(&[(302, target, ""), (200, "", "x")]);
            let r = WebDav::new(&s, URL, "u", "p").unwrap().get("f");
            if target.starts_with("//") {
                assert!(s.1.borrow().iter().all(|r| r.url.starts_with("https://dav.example/")));
            } else {
                assert!(matches!(r, Err(DavError::Address(_))), "{target}");
                assert_eq!(s.1.borrow().len(), 1);
            }
        }
        let endless: Vec<_> = (0..9).map(|_| (302, "/x", "")).collect();
        assert_eq!(WebDav::new(&script(&endless), URL, "u", "p").unwrap().get("f"), Err(DavError::NotWebDav));
    }

    #[test]
    fn errors() {
        let error = |status| WebDav::new(&script(&[(status, "", "<html>")]), URL, "u", "p").unwrap().list().unwrap_err();
        assert_eq!(error(401), DavError::Login);
        assert_eq!(error(200), DavError::NotWebDav);
        assert_eq!(error(207), DavError::NotWebDav);
        assert_eq!(error(405), DavError::NotWebDav);
        assert_eq!(error(500), DavError::Status(500));
        assert_eq!(WebDav::new(&script(&[]), URL, "u", "p").unwrap().list(), Err(DavError::Network("offline".into())));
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
        assert_eq!(parse_listing("<html/>"), Err(DavError::NotWebDav));
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
    }
}
