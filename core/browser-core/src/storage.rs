//! Places where devices leave files for each other. The platform sends the requests.

use crate::calendar::{Collection, Entries};
use crate::sync::RemoteFile;
use crate::webdav::WebDav;
use serde::Deserialize;
use std::cell::RefCell;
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
///
/// Addresses that are not for the web stand for a folder of the device, see [`Folder`].
pub trait Http {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String>;
}

/// Larger files are refused.
pub const LIMIT: usize = 64 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageError {
    /// The address is not usable, with the reason.
    Address(String),
    /// User name or password refused.
    Login,
    /// The server only accepts a way to log in that we do not know.
    LoginMethod,
    /// What was requested.
    NotFound(String),
    /// The file exists already.
    Exists,
    /// Storage full.
    Full,
    /// The user may not do this.
    Refused(String),
    Status(String, u16),
    /// The answer is not what such a server would send.
    NotWebDav,
    /// The server gives back something else than it was given.
    Altered,
    /// There is no calendar or address book for us, and none can be made. With the reason.
    NoCollection(String),
    Network(String),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address(why) => f.write_str(why),
            Self::Login => f.write_str("the server refused the user name or password"),
            Self::LoginMethod => f.write_str("the server does not accept passwords in the usual way (\"Basic\")"),
            Self::NotFound(what) => write!(f, "not found on the server ({what})"),
            Self::Exists => f.write_str("the file exists already"),
            Self::Full => f.write_str("the storage is full"),
            Self::Refused(what) => write!(f, "the server does not allow this ({what})"),
            Self::Status(what, status) => write!(f, "the server answered with status {status} ({what})"),
            Self::NotWebDav => f.write_str("there is no such service at this address"),
            Self::Altered => f.write_str("the server changes what is stored there, so it cannot be used"),
            Self::NoCollection(why) => f.write_str(why),
            Self::Network(e) => write!(f, "no connection: {e}"),
        }
    }
}

impl std::error::Error for StorageError {}

pub type Result<T, E = StorageError> = std::result::Result<T, E>;

/// A directory. Names consist of letters, digits, `.` and `-`.
pub trait Storage {
    fn list(&self) -> Result<Vec<RemoteFile>>;
    fn get(&self, name: &str) -> Result<Vec<u8>>;
    fn put(&self, name: &str, content: &[u8]) -> Result<()>;
    /// Writes a file only if there is none, as far as the server supports it.
    fn put_new(&self, name: &str, content: &[u8]) -> Result<()>;
    /// Also succeeds if there is no such file.
    fn delete(&self, name: &str) -> Result<()>;
    /// Makes the directory. To be called if [`Self::list`] does not find it.
    fn prepare(&self) -> Result<()>;

    /// Fails with [`StorageError::Exists`] if there is such a file.
    fn create(&self, name: &str, content: &[u8]) -> Result<()> {
        match self.put_new(name, content) {
            Ok(()) => Ok(()),
            Err(e @ (StorageError::Network(_) | StorageError::Login | StorageError::LoginMethod | StorageError::Full)) => Err(e),
            // Some servers do not understand the condition, and then refuse the request.
            Err(_) => match self.get(name) {
                Ok(_) => Err(StorageError::Exists),
                Err(StorageError::NotFound(_)) => self.put(name, content),
                Err(e) => Err(e),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    WebDav,
    /// Events of a calendar.
    CalDav,
    /// Contacts of an address book.
    CardDav,
    /// A folder on the device.
    Folder,
}

/// Where to synchronise.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Account {
    #[serde(default)]
    pub kind: Kind,
    pub url: String,
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub password: String,
}

impl Account {
    pub fn open<'a>(&self, http: &'a dyn Http) -> Result<Box<dyn Storage + 'a>> {
        Ok(match self.kind {
            Kind::WebDav => Box::new(WebDav::new(http, &self.url, &self.user, &self.password)?),
            Kind::CalDav => Box::new(Entries::new(WebDav::new(http, &self.url, &self.user, &self.password)?, Collection::Calendar)),
            Kind::CardDav => Box::new(Entries::new(WebDav::new(http, &self.url, &self.user, &self.password)?, Collection::AddressBook)),
            Kind::Folder => Box::new(Folder { http, url: self.url.clone() }),
        })
    }
}

/// A folder on the device, which something else may copy to other devices. The platform answers
/// requests to its address, with the name of the file in the header `Name`: `GET`, `PUT` and
/// `DELETE` as a server would, and `LIST` with [`RemoteFile`]s as JSON.
struct Folder<'a> {
    http: &'a dyn Http,
    url: String,
}

impl Folder<'_> {
    fn request(&self, method: &'static str, name: &str, body: &[u8]) -> Result<Vec<u8>> {
        let request = HttpRequest {
            method,
            url: self.url.clone(),
            headers: vec![("Name".into(), name.into())],
            body: body.to_vec(),
            limit: LIMIT,
        };
        let response = self.http.send(&request).map_err(StorageError::Address)?;
        match response.status {
            200..=299 => Ok(response.body),
            404 => Err(StorageError::NotFound(name.into())),
            status => Err(StorageError::Status(format!("{method} {name}"), status)),
        }
    }
}

impl Storage for Folder<'_> {
    fn list(&self) -> Result<Vec<RemoteFile>> {
        serde_json::from_slice(&self.request("LIST", "", b"")?).map_err(|e| StorageError::Address(e.to_string()))
    }

    fn get(&self, name: &str) -> Result<Vec<u8>> {
        self.request("GET", name, b"")
    }

    fn put(&self, name: &str, content: &[u8]) -> Result<()> {
        self.request("PUT", name, content).map(drop)
    }

    fn put_new(&self, name: &str, content: &[u8]) -> Result<()> {
        match self.get(name) {
            Ok(_) => Err(StorageError::Exists),
            Err(StorageError::NotFound(_)) => self.put(name, content),
            Err(e) => Err(e),
        }
    }

    fn delete(&self, name: &str) -> Result<()> {
        match self.request("DELETE", name, b"") {
            Ok(_) | Err(StorageError::NotFound(_)) => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn prepare(&self) -> Result<()> {
        Err(StorageError::Address("the folder does not exist any more".into()))
    }
}

/// Writes down what was requested and what came back, without contents and passwords, so that users
/// can find out (or tell others) why something does not work.
pub struct Recorder<'a> {
    http: &'a dyn Http,
    lines: RefCell<Vec<String>>,
}

impl<'a> Recorder<'a> {
    pub fn new(http: &'a dyn Http) -> Self {
        Self { http, lines: RefCell::default() }
    }

    pub fn into_lines(self) -> Vec<String> {
        self.lines.into_inner()
    }
}

impl Http for Recorder<'_> {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        let response = self.http.send(request);
        let name = request.headers.iter().find(|(n, _)| n == "Name").map(|(_, v)| v.as_str());
        let result = match &response {
            Ok(r) => match r.header("Location") {
                Some(to) => format!("{} to {to}", r.status),
                None => r.status.to_string(),
            },
            Err(e) => e.clone(),
        };
        self.lines.borrow_mut().push(format!("{} {}: {result}", request.method, name.unwrap_or(&request.url)));
        response
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A folder as the platform gives it to us.
    #[derive(Default)]
    pub struct Files(pub RefCell<BTreeMap<String, Vec<u8>>>, RefCell<u64>);

    impl Http for Files {
        fn send(&self, r: &HttpRequest) -> Result<HttpResponse, String> {
            assert_eq!(r.url, "content://x/tree/1");
            let name = &r.headers[0].1;
            let mut files = self.0.borrow_mut();
            let (status, body) = match r.method {
                "LIST" => (200, serde_json::to_vec(&files.iter().map(|(n, c)| RemoteFile { name: n.clone(), tag: format!("{} {}", c.len(), self.1.borrow()) }).collect::<Vec<_>>()).unwrap()),
                "GET" => files.get(name).map_or((404, Vec::new()), |c| (200, c.clone())),
                "PUT" => {
                    *self.1.borrow_mut() += 1;
                    files.insert(name.clone(), r.body.clone());
                    (200, Vec::new())
                }
                _ => (if files.remove(name).is_some() { 200 } else { 404 }, Vec::new()),
            };
            Ok(HttpResponse { status, headers: Vec::new(), body })
        }
    }

    #[test]
    fn folders() {
        let files = Files::default();
        let record = Recorder::new(&files);
        let account = Account { kind: Kind::Folder, url: "content://x/tree/1".into(), ..Account::default() };
        let folder = account.open(&record).unwrap();
        folder.create("a", b"1").unwrap();
        assert_eq!(folder.create("a", b"2"), Err(StorageError::Exists));
        folder.put("a", b"3").unwrap();
        assert_eq!(folder.get("a"), Ok(b"3".to_vec()));
        assert_eq!(folder.list().unwrap()[0].name, "a");
        folder.delete("a").unwrap();
        folder.delete("a").unwrap();
        assert_eq!(folder.get("a"), Err(StorageError::NotFound("a".into())));
        drop(folder);
        assert_eq!(record.into_lines()[..2], ["GET a: 404", "PUT a: 200"]);
    }
}
