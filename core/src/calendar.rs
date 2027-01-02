//! Files in a calendar (CalDAV) or an address book (CardDAV), for providers without file storage.
//! See `docs/FORMAT.md`, section 5.4.
//!
//! Each file is an event or a contact, with its content as text in the description or note. Large
//! files are split. Both protocols are WebDAV with other content.

use crate::storage::{Account, Http, Kind, Result, Storage, StorageError};
use crate::sync::RemoteFile;
use crate::webdav::{DAV, Listed, WebDav, XML, for_each_listed, origin, path, resolve};
use base64::{Engine as _, prelude::BASE64_URL_SAFE_NO_PAD};
use serde::Serialize;
use std::cell::RefCell;

/// Name of the calendar or address book that is made for synchronisation.
pub const NAME: &str = "browser-sync";

const MARK: &str = "browser-sync.1";

/// Bytes per entry. As text a third more, which still fits into columns of 64 KB, a common limit.
const PART: usize = 45_000;
const MAX_PARTS: usize = crate::storage::LIMIT / PART;

const CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
const CARDDAV: &str = "urn:ietf:params:xml:ns:carddav";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collection {
    Calendar,
    AddressBook,
}

impl Collection {
    fn suffix(self) -> &'static str {
        if self == Self::Calendar { ".ics" } else { ".vcf" }
    }

    fn mime(self) -> &'static str {
        if self == Self::Calendar { "text/calendar; charset=utf-8" } else { "text/vcard; charset=utf-8" }
    }

    fn namespace(self) -> &'static str {
        if self == Self::Calendar { CALDAV } else { CARDDAV }
    }

    /// The element that marks such a collection.
    fn element(self) -> &'static str {
        if self == Self::Calendar { "calendar" } else { "addressbook" }
    }

    fn home(self) -> &'static str {
        if self == Self::Calendar { "calendar-home-set" } else { "addressbook-home-set" }
    }

    /// The last part of the address of a new one. Some servers keep both kinds in one place.
    fn directory(self) -> &'static str {
        if self == Self::Calendar { NAME } else { "browser-sync-contacts" }
    }

    fn describe(self) -> &'static str {
        if self == Self::Calendar { "calendar" } else { "address book" }
    }
}

// ---- Entries ----

/// The text of an entry. It has to survive servers that take entries apart and write them anew, so
/// it only uses what every one of them has to keep.
fn entry(collection: Collection, component: &str, uid: &str, text: &str) -> String {
    let title = "Browser synchronisation (do not change)";
    let (head, property, tail): (Vec<String>, _, Vec<String>) = match collection {
        Collection::Calendar => (
            vec![
                "BEGIN:VCALENDAR".into(),
                "VERSION:2.0".into(),
                "PRODID:-//browser-sync//1//EN".into(),
                format!("BEGIN:{component}"),
                format!("UID:{uid}"),
                // Long ago, so that it is not in the way.
                "DTSTAMP:20000101T000000Z".into(),
                "DTSTART;VALUE=DATE:20000101".into(),
                format!("SUMMARY:{title}"),
            ],
            "DESCRIPTION",
            vec![format!("END:{component}"), "END:VCALENDAR".into()],
        ),
        Collection::AddressBook => (
            vec![
                "BEGIN:VCARD".into(),
                "VERSION:3.0".into(),
                "PRODID:-//browser-sync//1//EN".into(),
                format!("UID:{uid}"),
                format!("FN:{title}"),
                format!("N:{title};;;;"),
            ],
            "NOTE",
            vec!["END:VCARD".into()],
        ),
    };
    let mut out = String::with_capacity(text.len() * 78 / 74 + 400);
    for line in head {
        out.push_str(&line);
        out.push_str("\r\n");
    }
    // Lines have at most 75 characters.
    let line = format!("{property}:{text}");
    let (first, mut rest) = line.split_at(line.len().min(75));
    out.push_str(first);
    while !rest.is_empty() {
        let (next, after) = rest.split_at(rest.len().min(74));
        out.push_str("\r\n ");
        out.push_str(next);
        rest = after;
    }
    out.push_str("\r\n");
    for line in tail {
        out.push_str(&line);
        out.push_str("\r\n");
    }
    out
}

/// The text that [`entry`] was given, wherever the server has put it.
fn text_of(entry: &str) -> Option<String> {
    let unfolded = entry.replace("\r\n ", "").replace("\r\n\t", "").replace("\n ", "").replace("\n\t", "");
    unfolded.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        let name = name.split(';').next()?.rsplit('.').next()?;
        if !name.eq_ignore_ascii_case("DESCRIPTION") && !name.eq_ignore_ascii_case("NOTE") {
            return None;
        }
        let value: String = value.chars().filter(|c| !c.is_whitespace()).collect();
        value.starts_with(MARK).then_some(value)
    })
}

/// A part of a file: how many there are, which version of the file it belongs to, and its content.
#[derive(Debug, PartialEq, Eq)]
struct Part {
    count: usize,
    version: String,
    content: Vec<u8>,
}

impl Part {
    fn encode(&self) -> String {
        format!("{MARK}.{}.{}.{}", self.count, self.version, BASE64_URL_SAFE_NO_PAD.encode(&self.content))
    }

    fn decode(entry: &[u8]) -> Result<Self> {
        let text = text_of(&String::from_utf8_lossy(entry)).ok_or(StorageError::Altered)?;
        let mut fields = text[MARK.len()..].strip_prefix('.').ok_or(StorageError::Altered)?.splitn(3, '.');
        let mut next = || fields.next().ok_or(StorageError::Altered);
        let count = next()?.parse().map_err(|_| StorageError::Altered)?;
        let version = next()?.to_string();
        let content = BASE64_URL_SAFE_NO_PAD.decode(next()?).map_err(|_| StorageError::Altered)?;
        if count == 0 || count > MAX_PARTS {
            return Err(StorageError::Altered);
        }
        Ok(Self { count, version, content })
    }
}

/// Names of parts after the first one: `<file>-<version>-<number>`.
fn part_name(file: &str, version: &str, number: usize) -> String {
    format!("{file}-{version}-{number}")
}

/// The file and version that a part belongs to.
fn file_of_part(name: &str) -> Option<(&str, &str)> {
    let (rest, number) = name.rsplit_once('-')?;
    let (file, version) = rest.rsplit_once('-')?;
    let is_part = number.parse::<usize>().is_ok() && version.len() == 16 && version.bytes().all(|b| b.is_ascii_hexdigit()) && file.contains('.');
    is_part.then_some((file, version))
}

/// A calendar or address book as a directory.
pub struct Entries<'a> {
    dav: WebDav<'a>,
    collection: Collection,
    /// Parts of files that were there when the files were listed.
    parts: RefCell<Vec<String>>,
}

impl<'a> Entries<'a> {
    pub fn new(dav: WebDav<'a>, collection: Collection) -> Self {
        Self { dav, collection, parts: RefCell::default() }
    }

    fn read(&self, name: &str) -> Result<Part> {
        Part::decode(&self.dav.get(&format!("{name}{}", self.collection.suffix()))?)
    }

    fn write_entry(&self, name: &str, part: &Part, new: bool) -> Result<()> {
        let file = format!("{name}{}", self.collection.suffix());
        let write = |component| {
            let text = entry(self.collection, component, name, &part.encode());
            self.dav.write(&file, self.collection.mime(), text.as_bytes(), new)
        };
        match write("VEVENT") {
            // A calendar that is only for tasks.
            Err(StorageError::Refused(_) | StorageError::Status(_, 400..=499)) if self.collection == Collection::Calendar => write("VTODO"),
            result => result,
        }
    }

    fn write(&self, name: &str, content: &[u8], new: bool) -> Result<()> {
        let chunks: Vec<&[u8]> = if content.is_empty() { vec![content] } else { content.chunks(PART).collect() };
        let version = crate::vault::new_device_id();
        let part = |chunk: &[u8]| Part { count: chunks.len(), version: version.clone(), content: chunk.into() };
        // The first part refers to the others, so it comes last. Until then, others read the old
        // version.
        for (i, chunk) in chunks.iter().enumerate().skip(1) {
            self.write_entry(&part_name(name, &version, i), &part(chunk), false)?;
        }
        self.write_entry(name, &part(chunks[0]), new)?;
        // Calendars are not made for this, so better look.
        if self.get(name)? != content {
            return Err(StorageError::Altered);
        }
        self.delete_parts(name, &version);
        Ok(())
    }

    /// Deletes all parts of a file except for those of one version.
    fn delete_parts(&self, name: &str, keep: &str) {
        self.parts.borrow_mut().retain(|part| {
            let old = file_of_part(part).is_some_and(|(file, version)| file == name && version != keep);
            !(old && self.dav.delete(&format!("{part}{}", self.collection.suffix())).is_ok())
        });
    }
}

impl Storage for Entries<'_> {
    fn list(&self) -> Result<Vec<RemoteFile>> {
        let mut files = self.dav.list()?;
        let suffix = self.collection.suffix();
        self.parts.borrow_mut().clear();
        files.retain_mut(|f| {
            let Some(name) = f.name.strip_suffix(suffix) else { return false };
            if file_of_part(name).is_some() {
                self.parts.borrow_mut().push(name.into());
                return false;
            }
            f.name = name.into();
            true
        });
        Ok(files)
    }

    fn get(&self, name: &str) -> Result<Vec<u8>> {
        let Part { count, version, mut content } = self.read(name)?;
        for i in 1..count {
            let part = self.read(&part_name(name, &version, i))?;
            if part.version != version {
                return Err(StorageError::Altered);
            }
            content.extend(part.content);
        }
        Ok(content)
    }

    fn put(&self, name: &str, content: &[u8]) -> Result<()> {
        self.write(name, content, false)
    }

    fn put_new(&self, name: &str, content: &[u8]) -> Result<()> {
        self.write(name, content, true)
    }

    fn delete(&self, name: &str) -> Result<()> {
        self.dav.delete(&format!("{name}{}", self.collection.suffix()))?;
        self.delete_parts(name, "");
        Ok(())
    }

    fn prepare(&self) -> Result<()> {
        Err(StorageError::NoCollection(format!("the {} does not exist any more", self.collection.describe())))
    }
}

// ---- Finding them ----

/// A calendar or address book of the user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Found {
    pub url: String,
    pub name: String,
}

struct Finder<'a> {
    dav: WebDav<'a>,
    collection: Collection,
}

/// What is known about an address.
#[derive(Default)]
struct About {
    is_collection: bool,
    homes: Vec<String>,
    principal: Option<String>,
}

impl Finder<'_> {
    fn properties(&self) -> String {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?><propfind xmlns="DAV:" xmlns:c="{}"><prop><resourcetype/><displayname/><current-user-principal/><c:{}/>{}</prop></propfind>"#,
            self.collection.namespace(),
            self.collection.home(),
            if self.collection == Collection::Calendar { "<c:supported-calendar-component-set/>" } else { "" },
        )
    }

    /// Calls `f` with the address and properties of everything at `url`, and returns the address
    /// that has answered.
    fn look(&self, url: &str, depth: &str, mut f: impl FnMut(String, &Listed)) -> Result<()> {
        let (response, base) = self.dav.request_from("PROPFIND", url, &[("Depth", depth), XML], self.properties().as_bytes())?;
        if response.status != 207 {
            return Err(StorageError::NotWebDav);
        }
        for_each_listed(&String::from_utf8_lossy(&response.body), |l| f(resolve(&base, &l.href), l))
    }

    fn is_ours(&self, l: &Listed) -> bool {
        l.find(DAV, "resourcetype").is_some_and(|t| {
            t.children().any(|n| n.tag_name().name() == self.collection.element() && n.tag_name().namespace() == Some(self.collection.namespace()))
        })
    }

    fn about(&self, url: &str) -> Result<About> {
        let mut about = About::default();
        self.look(url, "0", |at, l| {
            let inside = |node: roxmltree::Node| -> Vec<String> {
                node.descendants().filter(|n| n.tag_name().name() == "href").filter_map(|n| n.text()).map(|t| resolve(&at, t.trim())).collect()
            };
            about.is_collection |= self.is_ours(l);
            about.homes.extend(l.find(self.collection.namespace(), self.collection.home()).map(inside).unwrap_or_default());
            about.principal = about.principal.take().or_else(|| l.find(DAV, "current-user-principal").map(inside)?.pop());
        })?;
        Ok(about)
    }

    /// The places where the user can have calendars or address books. If the address is one itself,
    /// returns an error with it.
    fn homes(&self) -> Result<Result<Vec<String>, String>> {
        let server = origin(&self.dav.directory);
        let well_known = format!("{server}/.well-known/{}", if self.collection == Collection::Calendar { "caldav" } else { "carddav" });
        let mut problem = StorageError::NotWebDav;
        for (i, start) in [self.dav.directory.clone(), well_known, format!("{server}/")].into_iter().enumerate() {
            match self.about(&start) {
                Ok(about) if about.is_collection && i == 0 => return Ok(Err(start)),
                Ok(about) if !about.homes.is_empty() => return Ok(Ok(about.homes)),
                Ok(About { principal: Some(principal), .. }) => {
                    let homes = self.about(&principal)?.homes;
                    if !homes.is_empty() {
                        return Ok(Ok(homes));
                    }
                }
                Ok(_) => {}
                // These will not get better.
                Err(e @ (StorageError::Network(_) | StorageError::Login | StorageError::LoginMethod)) => return Err(e),
                // The address that the user gave is the most interesting one, unless another one helps.
                Err(e) if i == 0 || matches!(e, StorageError::Address(_)) => problem = e,
                Err(_) => {}
            }
        }
        Err(match problem {
            e @ StorageError::Address(_) => e,
            _ => StorageError::NoCollection(format!("there is no {} at this address", self.collection.describe())),
        })
    }

    fn inside(&self, homes: &[String]) -> Result<Vec<Found>> {
        let mut found: Vec<Found> = Vec::new();
        for home in homes {
            self.look(home, "1", |url, l| {
                let components: Vec<&str> = l
                    .find(CALDAV, "supported-calendar-component-set")
                    .map(|s| s.children().filter_map(|n| n.attribute("name")).collect())
                    .unwrap_or_default();
                let usable = components.is_empty() || components.iter().any(|c| ["VEVENT", "VTODO"].contains(c));
                if self.is_ours(l) && usable && !found.iter().any(|f| f.url == url) {
                    let name = l.text("displayname").map_or_else(|| last(&url).to_string(), Into::into);
                    found.push(Found { url, name });
                }
            })?;
        }
        Ok(found)
    }

    fn create(&self, home: &str) -> Result<String> {
        let url = format!("{}/{}/", home.trim_end_matches('/'), self.collection.directory());
        let set = |root: &str, kind: &str| {
            format!(
                r#"<?xml version="1.0" encoding="utf-8"?><{root} xmlns:d="DAV:" xmlns:c="{}"><d:set><d:prop>{kind}<d:displayname>{NAME}</d:displayname></d:prop></d:set></{root}>"#,
                self.collection.namespace()
            )
        };
        let extended = |element: &str| set("d:mkcol", &format!("<d:resourcetype><d:collection/><c:{element}/></d:resourcetype>"));
        let result = match self.collection {
            Collection::Calendar => match self.dav.request("MKCALENDAR", &url, &[XML], set("c:mkcalendar", "").as_bytes()) {
                Err(StorageError::Status(..)) => self.dav.request("MKCOL", &url, &[XML], extended("calendar").as_bytes()),
                other => other,
            },
            Collection::AddressBook => self.dav.request("MKCOL", &url, &[XML], extended("addressbook").as_bytes()),
        };
        // Another device may have been faster, and not every server tells the truth.
        match (self.about(&url), result) {
            (Ok(About { is_collection: true, .. }), _) => Ok(url),
            (_, Err(e @ (StorageError::Network(_) | StorageError::Login))) => Err(e),
            (_, result) => Err(StorageError::NoCollection(format!(
                "the server does not let apps make a new {0}{1}. Make one with the name “{NAME}” on the website of the provider, or choose one of yours",
                self.collection.describe(),
                result.err().map_or(String::new(), |e| format!(" ({e})")),
            ))),
        }
    }
}

fn last(url: &str) -> &str {
    path(url).trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

fn finder<'a>(http: &'a dyn Http, account: &Account) -> Result<Finder<'a>> {
    let collection = if account.kind == Kind::CardDav { Collection::AddressBook } else { Collection::Calendar };
    Ok(Finder { dav: WebDav::new(http, &account.url, &account.user, &account.password)?, collection })
}

/// All calendars or address books of the account.
pub fn list(http: &dyn Http, account: &Account) -> Result<Vec<Found>> {
    let finder = finder(http, account)?;
    match finder.homes()? {
        Ok(homes) => finder.inside(&homes),
        Err(url) => Ok(vec![Found { name: last(&url).into(), url }]),
    }
}

/// The address of the calendar or address book to use: the one at the given address, or one with our
/// name, or one that contains a file `marker`, or a new one.
pub fn find(http: &dyn Http, account: &Account, marker: &str) -> Result<String> {
    let finder = finder(http, account)?;
    let homes = match finder.homes()? {
        Ok(homes) => homes,
        Err(url) => return Ok(url),
    };
    let found = finder.inside(&homes)?;
    if let Some(f) = found.iter().find(|f| last(&f.url) == finder.collection.directory() || f.name.trim().eq_ignore_ascii_case(NAME)) {
        return Ok(f.url.clone());
    }
    for f in found {
        let account = Account { url: f.url.clone(), ..account.clone() };
        if account.open(http)?.get(marker).is_ok() {
            return Ok(f.url);
        }
    }
    finder.create(&homes[0])
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::webdav::tests::Server;

    pub fn account(kind: Kind) -> Account {
        Account { kind, url: "https://dav.example".into(), user: "u".into(), password: "p".into() }
    }

    /// A server with a calendar and an address book of the user.
    pub fn server() -> Server {
        let server = Server::default();
        server.directories.borrow_mut().extend([("/principals/me/".to_string(), ""), ("/home/".into(), ""), ("/home/work/".into(), "calendar"), ("/home/friends/".into(), "addressbook")]);
        server
    }

    fn names(server: &Server) -> Vec<String> {
        server.files.borrow().keys().map(|k| k.rsplit('/').next().unwrap().to_string()).collect()
    }

    #[test]
    fn files_become_entries() {
        for kind in [Kind::CalDav, Kind::CardDav] {
            let server = server();
            let url = find(&server, &account(kind), "vault.json").unwrap();
            assert_eq!(url, format!("https://dav.example/home/{}/", if kind == Kind::CalDav { "browser-sync" } else { "browser-sync-contacts" }));
            // Also the next time.
            assert_eq!(find(&server, &account(kind), "vault.json").unwrap(), url);
            let account = Account { url, ..account(kind) };
            let storage = account.open(&server).unwrap();
            assert_eq!(storage.list(), Ok(vec![]));
            storage.create("vault.json", b"{}").unwrap();
            assert_eq!(storage.create("vault.json", b"{}"), Err(StorageError::Exists));
            assert_eq!(storage.get("vault.json").unwrap(), b"{}");

            // Large files have parts. Those of old versions disappear.
            let large: Vec<u8> = (0..PART * 2 + 1).map(|i| (i * i % 251) as u8).collect();
            for content in [&large[..], &large[1..], &large[..PART], &large[2..], b""] {
                assert_eq!(storage.list().unwrap().len(), if content == &large[..] { 1 } else { 2 });
                storage.put("dev-0123456789abcdef.bin", content).unwrap();
                assert_eq!(storage.get("dev-0123456789abcdef.bin").unwrap(), content);
                assert_eq!(names(&server).len(), 1 + content.len().div_ceil(PART).max(1));
            }
            storage.put("dev-0123456789abcdef.bin", &large).unwrap();
            storage.list().unwrap();
            storage.delete("dev-0123456789abcdef.bin").unwrap();
            assert_eq!(names(&server).len(), 1);
            for (_, text) in server.files.borrow().values() {
                let text = String::from_utf8(text.clone()).unwrap();
                assert!(text.split("\r\n").all(|l| l.len() <= 75) && text.ends_with("\r\n"));
            }
        }
    }

    #[test]
    fn places_are_found() {
        let server = server();
        let all = list(&server, &account(Kind::CalDav)).unwrap();
        assert_eq!(all, [Found { url: "https://dav.example/home/work/".into(), name: "Name of /home/work/".into() }]);
        assert_eq!(list(&server, &account(Kind::CardDav)).unwrap()[0].url, "https://dav.example/home/friends/");

        // A calendar can also be given directly.
        let direct = Account { url: "https://dav.example/home/work".into(), ..account(Kind::CalDav) };
        assert_eq!(find(&server, &direct, "vault.json").unwrap(), "https://dav.example/home/work/");
        // One that contains what we look for is preferred to a new one.
        Account { url: "https://dav.example/home/work/".into(), ..account(Kind::CalDav) }.open(&server).unwrap().put("vault.json", b"x").unwrap();
        assert_eq!(find(&server, &account(Kind::CalDav), "vault.json").unwrap(), "https://dav.example/home/work/");

        let server = Server { no_new: Some(403), ..tests::server() };
        let error = find(&server, &account(Kind::CalDav), "vault.json").unwrap_err();
        assert!(error.to_string().contains("browser-sync") && error.to_string().contains("MKCALENDAR"), "{error}");
        let empty = Server::default();
        assert!(matches!(find(&empty, &account(Kind::CalDav), "x"), Err(StorageError::NoCollection(_) | StorageError::NotFound(_))));
    }

    #[test]
    fn entries_written_anew_by_servers() {
        let part = Part { count: 1, version: "0123456789abcdef".into(), content: (0..=255).collect() };
        let calendar = entry(Collection::Calendar, "VEVENT", "a.bin", &part.encode());
        let card = entry(Collection::AddressBook, "", "a.bin", &part.encode());
        assert!(calendar.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n") && calendar.contains("\r\nUID:a.bin\r\n"));
        let unfolded = calendar.replace("\r\n ", "");
        for text in [
            calendar.clone(),
            card.clone(),
            calendar.replace("\r\n", "\n"),
            unfolded.clone(),
            unfolded.replace("DESCRIPTION:", "description;LANGUAGE=de:"),
            calendar.replace("BEGIN:VEVENT\r\n", "BEGIN:VEVENT\r\nDESCRIPTION:Something else\r\n"),
            card.replace("NOTE:", "item1.NOTE:"),
        ] {
            assert_eq!(Part::decode(text.as_bytes()).as_ref(), Ok(&part), "{text}");
        }
        // Cut off, or nothing of ours.
        for text in [unfolded[..unfolded.len() / 2 - 1].to_string(), "BEGIN:VCALENDAR".into(), "DESCRIPTION:browser-sync.1.0.x.".into()] {
            assert!(Part::decode(text.as_bytes()).as_ref() != Ok(&part));
        }
        assert_eq!(file_of_part("dev-0123456789abcdef.bin"), None);
        assert_eq!(file_of_part("dev-0123456789abcdef.bin-0123456789abcdef-12"), Some(("dev-0123456789abcdef.bin", "0123456789abcdef")));
    }

    #[test]
    fn servers_that_shorten_texts_are_noticed() {
        let server = Server { rewrite: Some(|t| t.chars().take(20_000).collect()), ..tests::server() };
        let url = find(&server, &account(Kind::CalDav), "vault.json").unwrap();
        let account = Account { url, ..account(Kind::CalDav) };
        let storage = account.open(&server).unwrap();
        storage.put("vault.json", b"small").unwrap();
        assert_eq!(storage.put("dev-0123456789abcdef.bin", &[7; PART]), Err(StorageError::Altered));
    }
}
