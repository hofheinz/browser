//! Synchronisation over any storage that can list, read, write and delete files.
//!
//! Each device writes only its own file, which contains its merged view of all records, and reads
//! the others. This module decides what to do; the client does the input and output:
//!
//! 1. list the files with their tags (ETag, or modification time and size),
//! 2. read the files [`Sync::wanted`] names, and pass each to [`Sync::received`],
//! 3. if [`Sync::outgoing`] returns a file, write it and call [`Sync::uploaded`],
//! 4. delete the files [`Sync::obsolete`] names.
//!
//! The state must be saved together with the records.

use crate::records::{self, FormatError, Records, Stamp};
use crate::sharing::{self, Sharing};
use crate::store::Store;
use crate::vault::{self, VAULT_FILE, Vault, VaultError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// A device uploads its file at least this often, even without changes, to show that it is active.
const REFRESH_MS: u64 = 30 * DAY_MS;
/// Files not refreshed for this long are ignored and deleted. Must be shorter than
/// [`records::TOMBSTONE_LIFETIME_MS`], or deleted records could come back.
const ABANDONED_MS: u64 = 365 * DAY_MS;

/// Tags of many servers consist of size and modification time in seconds, and files are padded to
/// few different sizes. Two versions within a second could look the same.
const PAUSE_MS: u64 = 3000;

/// Collections with this prefix never leave the device.
pub const LOCAL_PREFIX: &str = "local/";

/// A file in the remote directory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteFile {
    pub name: String,
    /// Changes whenever the content changes.
    pub tag: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Peer {
    /// Tag of the last version that was read. Empty after a failure, so that it is read again.
    tag: String,
    /// Highest counter seen.
    counter: u64,
    /// When the device wrote the file.
    written_ms: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SyncError {
    Vault(VaultError),
    Format(FormatError),
    /// The server returned an older version of a file than it did before.
    Replayed(String),
    UnknownFile(String),
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vault(e) => e.fmt(f),
            Self::Format(e) => e.fmt(f),
            Self::Replayed(d) => write!(f, "the server returned an old version of the data of device {d}"),
            Self::UnknownFile(n) => write!(f, "unexpected file {n}"),
        }
    }
}

impl std::error::Error for SyncError {}

impl From<VaultError> for SyncError {
    fn from(e: VaultError) -> Self {
        Self::Vault(e)
    }
}

/// Synchronisation state of one device with one vault.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Sync {
    peers: BTreeMap<String, Peer>,
    /// Counter of our last upload.
    counter: u64,
    uploaded_ms: u64,
    /// There are changes of this device that are not uploaded yet.
    pending: bool,
    /// How many there were since the program was started.
    #[serde(skip)]
    changes: u64,
    /// A file with a newer, incompatible format was found: read, but do not write any more.
    read_only: bool,
    vault_tag: String,
    /// ID of the vault.
    #[serde(default)]
    vault: String,
}

/// What the header line of a synchronised snapshot says besides the format.
fn written_at(snapshot: &str) -> u64 {
    snapshot
        .lines()
        .next()
        .and_then(|l| serde_json::from_str::<Value>(l).ok())
        .and_then(|h| Stamp::parse(h["written"].as_str()?))
        .map_or(0, |s| s.ms)
}

fn snapshot(store: &Store, now_ms: u64) -> String {
    let body = Sharing::of(store.records()).outgoing(store.records()).to_snapshot();
    let records = body.split_once('\n').map_or("", |(_, rest)| rest);
    let header = json!({
        "format": records::FORMAT_NAME, "major": records::MAJOR, "minor": records::MINOR,
        "written": Stamp { ms: now_ms, counter: 0 },
    });
    format!("{header}\n{records}")
}

impl Sync {
    /// State for a device that joins a vault. Everything it has counts as a change.
    pub fn new() -> Self {
        Self { pending: true, ..Self::default() }
    }

    /// Starts anew with a vault. Returns whether it is another one than before.
    pub fn join(&mut self, vault: &Vault) -> bool {
        let old = std::mem::replace(self, Self { vault: vault.id(), ..Self::new() });
        !old.vault.is_empty() && old.vault != self.vault
    }

    /// To be called after every change made on this device that others should get.
    pub fn changed(&mut self) {
        self.pending = true;
        self.changes += 1;
    }

    /// Counts the calls of [`Self::changed`].
    pub fn changes(&self) -> u64 {
        self.changes
    }

    pub fn has_pending(&self) -> bool {
        self.pending
    }

    /// Time of the last upload, or 0.
    pub fn uploaded_ms(&self) -> u64 {
        self.uploaded_ms
    }

    /// Whether the last upload was before a point in time.
    pub fn has_uploaded_before(&self, ms: u64) -> bool {
        self.uploaded_ms != 0 && self.uploaded_ms < ms
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Whether this device may have written files that it does not remember, because it had left the
    /// vault in between. Others would refuse a new file with a lower counter than the old one.
    pub fn is_new(&self) -> bool {
        self.counter == 0
    }

    /// Continues after the counter of the device's own file.
    pub fn resume(&mut self, vault: &Vault, device: &str, content: &[u8]) {
        if let Ok((counter, _)) = vault.unseal(device, content) {
            self.counter = self.counter.max(counter);
        }
    }

    /// Names of the files that have to be read, given the current listing.
    pub fn wanted(&self, files: &[RemoteFile], own_device: &str) -> Vec<String> {
        files
            .iter()
            .filter(|f| match vault::device_of(&f.name) {
                Some(d) => d != own_device && self.peers.get(d).is_none_or(|p| p.tag != f.tag),
                None => f.name == VAULT_FILE && f.tag != self.vault_tag,
            })
            .map(|f| f.name.clone())
            .collect()
    }

    /// Processes a file that was read. Returns the collections that changed.
    ///
    /// Errors concern only this file. The caller reports them and goes on with the others.
    pub fn received(&mut self, vault: &Vault, store: &mut Store, file: &RemoteFile, content: &[u8], now_ms: u64) -> Result<Vec<String>, SyncError> {
        if file.name == VAULT_FILE {
            let info = Vault::info(std::str::from_utf8(content).map_err(|_| VaultError::Damaged)?)?;
            if info.id != vault.id() {
                return Err(VaultError::OtherVault.into());
            }
            if info.epoch != vault.epoch() {
                return Err(VaultError::OtherEpoch.into());
            }
            self.vault_tag = file.tag.clone();
            return Ok(Vec::new());
        }
        let device = vault::device_of(&file.name).ok_or_else(|| SyncError::UnknownFile(file.name.clone()))?;
        let peer = self.peers.entry(device.into()).or_default();
        peer.tag.clear();
        let (counter, text) = vault.unseal(device, content)?;
        if counter < peer.counter {
            return Err(SyncError::Replayed(device.into()));
        }
        let written = written_at(&text);
        let mut incoming = match Records::from_snapshot(&text) {
            Ok((records, _)) => records,
            Err(e) => {
                self.read_only |= matches!(e, FormatError::TooNew(_));
                return Err(SyncError::Format(e));
            }
        };
        *peer = Peer { tag: file.tag.clone(), counter, written_ms: written };
        if written.saturating_add(ABANDONED_MS) < now_ms {
            // May contain records whose deletion everybody else has forgotten.
            return Ok(Vec::new());
        }
        incoming.expire_tombstones(now_ms);
        let mut changed = store.merge(&Sharing::of(store.records()).incoming(&incoming));
        changed.retain(|c| !sharing::is_aside(c));
        Ok(changed)
    }

    /// The file to write, if there is anything to write.
    pub fn outgoing(&self, vault: &Vault, store: &Store, device: &str, files: &[RemoteFile], now_ms: u64) -> Option<(String, Vec<u8>)> {
        let name = vault::file_name(device);
        let missing = !files.iter().any(|f| f.name == name);
        let due = self.uploaded_ms.saturating_add(REFRESH_MS) < now_ms;
        // Before files of other devices are deleted, ours has to contain what we got from them.
        let taking_over = !self.abandoned(files, now_ms).is_empty();
        if self.read_only || !(self.pending || missing || due || taking_over) {
            return None;
        }
        let text = snapshot(store, now_ms);
        Some((name, vault.seal(device, self.counter + 1, &text)))
    }

    /// How long to wait before writing the next version of our file.
    pub fn pause_ms(&self, now_ms: u64) -> u64 {
        // If the clock was turned back, nobody knows, but nobody waits for hours either.
        now_ms.checked_sub(self.uploaded_ms).map_or(PAUSE_MS, |passed| PAUSE_MS.saturating_sub(passed))
    }

    /// To be called when the file from [`Self::outgoing`] was written. `changes` is what
    /// [`Self::changes`] said when it was made; later ones have to wait for the next file.
    pub fn uploaded(&mut self, now_ms: u64, changes: u64) {
        self.counter += 1;
        self.uploaded_ms = now_ms;
        self.pending = self.changes != changes;
    }

    fn abandoned(&self, files: &[RemoteFile], now_ms: u64) -> Vec<String> {
        files
            .iter()
            .filter(|f| {
                vault::device_of(&f.name).and_then(|d| self.peers.get(d)).is_some_and(|p| {
                    p.tag == f.tag && p.written_ms.saturating_add(ABANDONED_MS) < now_ms
                })
            })
            .map(|f| f.name.clone())
            .collect()
    }

    /// Files that can be deleted, after our own was written.
    pub fn obsolete(&self, files: &[RemoteFile], now_ms: u64) -> Vec<String> {
        if self.read_only || self.uploaded_ms.saturating_add(DAY_MS) < now_ms {
            return Vec::new();
        }
        self.abandoned(files, now_ms)
    }

    /// Device IDs with the time of their last upload.
    pub fn devices(&self) -> impl Iterator<Item = (&str, u64)> {
        self.peers.iter().map(|(d, p)| (d.as_str(), p.written_ms))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Change, SWITCH};

    /// A storage server with the operations of WebDAV.
    #[derive(Default, Clone)]
    struct Server {
        files: BTreeMap<String, (u64, Vec<u8>)>,
        version: u64,
        transferred: usize,
    }

    impl Server {
        fn list(&self) -> Vec<RemoteFile> {
            self.files.iter().map(|(n, (v, _))| RemoteFile { name: n.clone(), tag: v.to_string() }).collect()
        }

        fn put(&mut self, name: &str, data: Vec<u8>) {
            self.version += 1;
            self.transferred += data.len();
            self.files.insert(name.into(), (self.version, data));
        }
    }

    struct Device {
        id: String,
        vault: Vault,
        store: Store,
        sync: Sync,
    }

    impl Device {
        fn new(vault: &Vault) -> Self {
            let id = vault::new_device_id();
            Self { store: Store::new(&id), id, vault: vault.clone(), sync: Sync::new() }
        }

        fn set(&mut self, key: &str, value: impl Into<Value>, now: u64) {
            self.store.apply(&[Change::new(SWITCH, key, value)], now).unwrap();
            self.sync.changed();
        }

        fn value(&self, key: &str) -> Option<&str> {
            self.store.get(SWITCH, key).and_then(Value::as_str)
        }

        fn run(&mut self, server: &mut Server, now: u64) -> Vec<SyncError> {
            let mut errors = Vec::new();
            let files = server.list();
            for name in self.sync.wanted(&files, &self.id) {
                let file = files.iter().find(|f| f.name == name).unwrap();
                let data = server.files[&name].1.clone();
                server.transferred += data.len();
                if let Err(e) = self.sync.received(&self.vault, &mut self.store, file, &data, now) {
                    errors.push(e);
                }
            }
            if let Some((name, data)) = self.sync.outgoing(&self.vault, &self.store, &self.id, &files, now) {
                server.put(&name, data);
                self.sync.uploaded(now, self.sync.changes());
            }
            for name in self.sync.obsolete(&files, now) {
                server.files.remove(&name);
            }
            errors
        }
    }

    fn setup() -> (Server, Vault) {
        let (vault, json) = Vault::create(None).unwrap();
        let mut server = Server::default();
        server.put(VAULT_FILE, json.into_bytes());
        (server, vault)
    }

    const T: u64 = 1_800_000_000_000;

    #[test]
    fn two_devices() {
        let (mut server, vault) = setup();
        let (mut a, mut b) = (Device::new(&vault), Device::new(&vault));
        a.set("cookies: x.example", "allow", T);
        assert_eq!(a.run(&mut server, T), []);
        assert_eq!(b.run(&mut server, T), []);
        assert_eq!(b.value("cookies: x.example"), Some("allow"));

        b.set("cookies: x.example", Value::Null, T + 10);
        b.run(&mut server, T + 10);
        a.run(&mut server, T + 20);
        assert_eq!(a.value("cookies: x.example"), None);

        // Without changes nothing is transferred.
        let before = server.transferred;
        for _ in 0..5 {
            a.run(&mut server, T + 30);
            b.run(&mut server, T + 30);
        }
        assert_eq!(server.transferred, before);
    }

    #[test]
    fn local_collections_stay_local() {
        let (mut server, vault) = setup();
        let mut a = Device::new(&vault);
        a.store.apply(&[Change::new("local/sync", "password", "secret"), Change::new("setting", "home", "x")], T).unwrap();
        a.run(&mut server, T);
        let mut b = Device::new(&vault);
        b.run(&mut server, T);
        assert_eq!(b.store.records().collections(), ["setting"]);
    }

    #[test]
    fn old_versions_from_the_server_are_noticed() {
        let (mut server, vault) = setup();
        let (mut a, mut b) = (Device::new(&vault), Device::new(&vault));
        a.set("cookies: x.example", "allow", T);
        a.run(&mut server, T);
        let old = server.files[&vault::file_name(&a.id)].1.clone();
        a.set("cookies: x.example", "block", T + 1);
        a.run(&mut server, T + 1);
        b.run(&mut server, T + 2);
        server.put(&vault::file_name(&a.id), old);
        assert_eq!(b.run(&mut server, T + 3), [SyncError::Replayed(a.id.clone())]);
        assert_eq!(b.value("cookies: x.example"), Some("block"));
        // It is asked for again, and recovers.
        a.sync.changed();
        a.run(&mut server, T + 4);
        assert_eq!(b.run(&mut server, T + 5), []);
    }

    #[test]
    fn damaged_file_does_not_stop_the_others() {
        let (mut server, vault) = setup();
        let (mut a, mut b, mut c) = (Device::new(&vault), Device::new(&vault), Device::new(&vault));
        a.set("cookies: a.example", "allow", T);
        b.set("cookies: b.example", "allow", T);
        a.run(&mut server, T);
        b.run(&mut server, T);
        server.files.get_mut(&vault::file_name(&a.id)).unwrap().1.truncate(200);
        server.put("notes.txt", b"unrelated".to_vec());
        // `b` had already merged the data of `a`, so nothing is lost.
        assert_eq!(c.run(&mut server, T).len(), 1);
        assert_eq!(c.value("cookies: a.example"), Some("allow"));
        assert_eq!(c.value("cookies: b.example"), Some("allow"));
    }

    #[test]
    fn newer_format_makes_read_only() {
        let (mut server, vault) = setup();
        let mut a = Device::new(&vault);
        let other = vault::new_device_id();
        server.put(&vault::file_name(&other), vault.seal(&other, 1, "{\"format\":\"browser-records\",\"major\":2}\n"));
        a.set("cookies: a.example", "allow", T);
        assert_eq!(a.run(&mut server, T), [SyncError::Format(FormatError::TooNew(2))]);
        assert!(a.sync.is_read_only());
        assert!(!server.files.contains_key(&vault::file_name(&a.id)));
    }

    #[test]
    fn versions_are_seconds_apart() {
        let mut sync = Sync::new();
        assert_eq!(sync.pause_ms(T), 0);
        sync.uploaded(T, sync.changes());
        assert_eq!((sync.pause_ms(T), sync.pause_ms(T + 1000), sync.pause_ms(T + 5000), sync.pause_ms(T - 1)), (3000, 2000, 0, 3000));
    }

    #[test]
    fn changes_during_an_upload_belong_to_the_next_one() {
        let mut sync = Sync::new();
        let before = sync.changes();
        sync.changed();
        sync.uploaded(T, before);
        assert!(sync.has_pending());
        sync.uploaded(T, sync.changes());
        assert!(!sync.has_pending());
    }

    #[test]
    fn abandoned_devices() {
        let (mut server, vault) = setup();
        let (mut a, mut b) = (Device::new(&vault), Device::new(&vault));
        a.set("cookies: a.example", "allow", T);
        a.run(&mut server, T);
        b.run(&mut server, T);
        // `b` never changes anything, but stays active.
        for month in 1..15 {
            b.run(&mut server, T + month * 31 * DAY_MS);
        }
        assert!(!server.files.contains_key(&vault::file_name(&a.id)));
        let mut c = Device::new(&vault);
        c.run(&mut server, T + 500 * DAY_MS);
        assert_eq!(c.value("cookies: a.example"), Some("allow"));
    }

    #[test]
    fn changed_key_is_reported() {
        let (mut server, vault) = setup();
        let mut a = Device::new(&vault);
        a.run(&mut server, T);
        let rotated = vault.rotated();
        server.put(VAULT_FILE, rotated.file(None).unwrap().into_bytes());
        assert_eq!(a.run(&mut server, T), [SyncError::Vault(VaultError::OtherEpoch)]);
    }

    #[test]
    fn everybody_converges() {
        let mut seed = 7u64;
        let mut rnd = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for _ in 0..40 {
            let (mut server, vault) = setup();
            let mut devices: Vec<Device> = (0..4).map(|_| Device::new(&vault)).collect();
            for step in 0..60u64 {
                let i = rnd(4);
                // Clocks differ by up to an hour.
                let now = T + step * 60_000 + i as u64 * 1_200_000;
                if rnd(2) == 0 {
                    let key = format!("cookies: {}.example", rnd(5));
                    let value = [json!("allow"), json!("block"), Value::Null][rnd(3)].clone();
                    devices[i].set(&key, value, now);
                } else {
                    assert_eq!(devices[i].run(&mut server, now), []);
                }
            }
            for _ in 0..2 {
                for d in &mut devices {
                    d.run(&mut server, T + 100_000_000);
                }
            }
            let texts: Vec<String> = devices.iter().map(|d| d.store.save()).collect();
            assert!(texts.iter().all(|t| *t == texts[0]));
        }
    }

    #[test]
    fn state_survives_serialisation() {
        let (mut server, vault) = setup();
        let mut a = Device::new(&vault);
        a.run(&mut server, T);
        let text = serde_json::to_string(&a.sync).unwrap();
        let again: Sync = serde_json::from_str(&text).unwrap();
        assert!(again.wanted(&server.list(), &a.id).is_empty());
        assert!(!again.has_pending());
    }
}
