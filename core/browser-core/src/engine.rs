//! Everything a client needs, for one directory on the device: the records, the compiled filter
//! lists with their updates, and synchronisation. Thread-safe; the client passes in the network.
//!
//! Files in the directory:
//!
//! | | |
//! |---|---|
//! | `records.jsonl`, `records.old.jsonl` | The records, and the version before the last change |
//! | `device` | ID of this device |
//! | `sync.json` | State of synchronisation (no secrets) |
//! | `lists/` | Downloaded filter lists, `state.json`, `catalogue.json` |
//! | `filters.bin` | The compiled lists |

use crate::bookmark_text::Outline;
use crate::bookmarks;
use crate::calendar;
use crate::filters::{Filters, PageFilters, Source, scriptlet_library};
use crate::lists::{self, Expanded, ListInfo};
use crate::rules::RequestType;
use crate::policy::{self, Answer, FramePlan, Incoming, Location, PagePlan};
use crate::records::FormatError;
use crate::store::{Change, ImportSummary, LIST, LineError, Store, USER_FILTER};
use crate::sharing::{Share, Sharing};
use crate::storage::{Account, Http, HttpRequest, Kind, Recorder, StorageError};
use crate::sync::{RemoteFile, Sync, SyncError};
use crate::vault::{self, VAULT_FILE, Vault, VaultError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const HOUR_MS: u64 = 60 * 60 * 1000;
const DEFAULT_EXPIRY_HOURS: u32 = 5 * 24;
const RETRY_HOURS: u64 = 6;
const CATALOGUE: &str = "catalogue.json";
const MAX_LIST: usize = 32 << 20;

/// ID of the pseudo-list that contains the user's own filters.
const USER_FILTERS: &str = "user-filters";

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Replaces a file so that a crash leaves either the old or the new content.
fn write_file(path: &Path, content: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    let mut file = fs::File::create(&temporary)?;
    file.write_all(content)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, path)
}

fn digest(parts: &[&[u8]]) -> String {
    let mut hash = Sha256::new();
    for p in parts {
        hash.update((p.len() as u64).to_le_bytes());
        hash.update(p);
    }
    hash.finalize().iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// What is known about the downloaded copy of a list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ListState {
    /// Where it was downloaded from, and the ETag it had there.
    url: String,
    tag: String,
    digest: String,
    title: Option<String>,
    checked_ms: u64,
    changed_ms: u64,
    expires_hours: u32,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ListStatus {
    #[serde(flatten)]
    info: ListInfo,
    on: bool,
    downloaded: bool,
    checked_ms: u64,
    changed_ms: u64,
    error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct UpdateReport {
    pub updated: Vec<String>,
    pub errors: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SyncReport {
    /// Collections changed by other devices.
    pub changed: Vec<String>,
    pub uploaded: bool,
    pub read_only: bool,
    pub errors: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum EngineError {
    Storage(StorageError),
    Vault(VaultError),
    /// There is no vault any more.
    NoVault,
    /// There is another vault.
    Replaced,
    /// Something else is synchronising.
    Busy,
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Storage(e) => e.fmt(f),
            Self::Vault(VaultError::WrongPassword) => f.write_str("there are already synchronised data, and the password for encryption is another one"),
            Self::Vault(e) => e.fmt(f),
            Self::NoVault => f.write_str("the synchronised data are not there any more. To store them again, enter a password for encryption in the settings of the connection"),
            Self::Replaced => f.write_str("another device has set up synchronisation anew. To take part, enter its password for encryption in the settings of the connection"),
            Self::Busy => f.write_str("another device or another part of the app is just doing the same. Please try again"),
        }
    }
}

impl std::error::Error for EngineError {}

impl From<StorageError> for EngineError {
    fn from(e: StorageError) -> Self {
        Self::Storage(e)
    }
}

impl From<VaultError> for EngineError {
    fn from(e: VaultError) -> Self {
        Self::Vault(e)
    }
}

/// Result of [`Engine::sync_connect`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Connected {
    /// The key of the vault. Secret.
    pub key: String,
    /// There was nothing before.
    pub created: bool,
    /// The address to use from now on, which for calendars can be another one than was entered.
    pub url: String,
}

pub struct Engine {
    directory: PathBuf,
    device: String,
    /// Languages of the user, like `de` or `en`, for the choice of regional lists.
    languages: Vec<String>,
    store: RwLock<Store>,
    filters: RwLock<Arc<Filters>>,
    /// Digest of everything the filters were compiled from.
    compiled: Mutex<String>,
    catalogue: RwLock<Vec<ListInfo>>,
    lists: Mutex<BTreeMap<String, ListState>>,
    pages: Mutex<HashMap<String, Arc<PageFilters>>>,
    sync: Mutex<Sync>,
    requests: Mutex<Vec<String>>,
    unsaved: AtomicBool,
    updating: Mutex<()>,
    exchanging: Mutex<()>,
    notices: Mutex<Vec<String>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Engine {
    /// Opens the directory, which is created if necessary. Damaged files are set aside and
    /// reported by [`Self::take_notices`].
    pub fn open(directory: &Path, languages: &[String]) -> io::Result<Self> {
        fs::create_dir_all(directory.join("lists"))?;
        let mut notices = Vec::new();
        let device_file = directory.join("device");
        let device = match fs::read_to_string(&device_file) {
            Ok(d) if vault::device_of(&vault::file_name(d.trim())).is_some() => d.trim().to_string(),
            _ => {
                let d = vault::new_device_id();
                write_file(&device_file, d.as_bytes())?;
                d
            }
        };
        let store = load_store(directory, &device, &mut notices);
        let catalogue = fs::read_to_string(directory.join("lists").join(CATALOGUE))
            .ok()
            .and_then(|t| lists::parse_catalogue(&t).ok())
            .unwrap_or_else(|| lists::parse_catalogue(lists::BUILTIN_CATALOGUE).expect("built-in catalogue"));
        let read_json = |name: &str| fs::read(directory.join(name)).ok();
        let list_states = read_json("lists/state.json").and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
        let sync = read_json("sync.json").and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_else(Sync::new);
        let (compiled, filters) = fs::read(directory.join("filters.bin"))
            .ok()
            .and_then(|data| load_filters(&data))
            .unwrap_or_else(|| (String::new(), Filters::compile(&[])));
        Ok(Self {
            directory: directory.into(),
            device,
            languages: languages.iter().map(|l| l.to_ascii_lowercase()).collect(),
            store: RwLock::new(store),
            filters: RwLock::new(Arc::new(filters)),
            compiled: Mutex::new(compiled),
            catalogue: RwLock::new(catalogue),
            lists: Mutex::new(list_states),
            pages: Mutex::default(),
            sync: Mutex::new(sync),
            requests: Mutex::default(),
            unsaved: AtomicBool::new(false),
            updating: Mutex::new(()),
            exchanging: Mutex::new(()),
            notices: Mutex::new(notices),
        })
    }

    pub fn device(&self) -> &str {
        &self.device
    }

    /// Messages for the user, for example about damaged files.
    pub fn take_notices(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.notices))
    }

    pub fn store(&self) -> RwLockReadGuard<'_, Store> {
        self.store.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn store_mut(&self) -> RwLockWriteGuard<'_, Store> {
        self.store.write().unwrap_or_else(PoisonError::into_inner)
    }

    fn filters(&self) -> Arc<Filters> {
        self.filters.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn catalogue(&self) -> Vec<ListInfo> {
        self.catalogue.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    // ---- Changes ----

    /// Lets the user change something. It only has to be uploaded if it is shared with others.
    fn edit<T, E>(&self, change: impl FnOnce(&mut Store) -> Result<T, E>) -> Result<T, E> {
        let mut store = self.store_mut();
        let before = store.clock();
        let result = change(&mut store)?;
        let shared = store.has_shared_since(before);
        drop(store);
        if shared {
            lock(&self.sync).changed();
        }
        self.unsaved.store(true, Ordering::Release);
        Ok(result)
    }

    pub fn apply(&self, changes: &[Change]) -> Result<(), String> {
        self.edit(|store| store.apply(changes, now_ms()))
    }

    /// Returns the ID of what was added.
    pub fn edit_bookmarks(&self, edit: &bookmarks::Edit) -> Result<Option<String>, String> {
        self.edit(|store| {
            let now = now_ms();
            let (changes, id) = bookmarks::edit(store, edit, now)?;
            store.apply(&changes, now)?;
            Ok(id)
        })
    }

    /// Adds the bookmarks of a file that another browser has exported.
    pub fn import_bookmarks(&self, html: &str) -> Result<bookmarks::Imported, String> {
        self.edit(|store| {
            let (changes, result) = bookmarks::import(store, html)?;
            store.apply(&changes, now_ms())?;
            Ok(result)
        })
    }

    /// Makes the bookmarks the same as in a text that was edited.
    pub fn set_bookmarks_text(&self, text: &str) -> Result<(), Vec<LineError>> {
        let outline = Outline::parse(text)?;
        let _ = self.edit(|store| {
            let now = now_ms();
            store.apply(&outline.changes(store, now), now)
        });
        Ok(())
    }

    /// Valid until the browser is closed.
    pub fn apply_temporarily(&self, changes: &[Change]) -> Result<(), String> {
        self.store_mut().apply_temporarily(changes)
    }

    pub fn clear_temporary(&self) {
        self.store_mut().clear_temporary();
    }

    pub fn keep_temporary(&self) {
        let _ = self.edit(|store| {
            store.keep_temporary(now_ms());
            Ok::<_, ()>(())
        });
    }

    pub fn set_rules_text(&self, text: &str) -> Result<(), Vec<LineError>> {
        self.edit(|store| store.set_rules_text(text, now_ms()))
    }

    pub fn set_user_filters(&self, text: &str) {
        let _ = self.edit(|store| {
            store.set_user_filters(text, now_ms());
            Ok::<_, ()>(())
        });
    }

    pub fn import(&self, snapshot: &str, replace: bool, dry_run: bool) -> Result<ImportSummary, FormatError> {
        self.edit(|store| store.import(snapshot, replace, dry_run, now_ms()))
    }

    /// Writes changes to disk. To be called soon after changes, but not on the main thread.
    pub fn save(&self) -> io::Result<()> {
        if !self.unsaved.swap(false, Ordering::AcqRel) {
            return Ok(());
        }
        let result = self.write_all();
        if result.is_err() {
            self.unsaved.store(true, Ordering::Release);
        }
        result
    }

    fn write_all(&self) -> io::Result<()> {
        // Also keeps two threads from writing at the same time.
        let sync = lock(&self.sync);
        let state = serde_json::to_vec(&*sync)?;
        let text = self.store().save();
        let path = self.directory.join("records.jsonl");
        if path.exists() {
            fs::copy(&path, self.directory.join("records.old.jsonl"))?;
        }
        // In this order: if only the records are written, files of other devices are merely read
        // again. The other way round, their changes would be lost.
        write_file(&path, text.as_bytes())?;
        write_file(&self.directory.join("sync.json"), &state)
    }

    // ---- Pages and requests ----

    pub fn plan(&self, page: &str) -> PagePlan {
        policy::plan(&self.store(), page)
    }

    pub fn check(&self, request: &Incoming) -> Answer {
        policy::check(&self.store(), &self.filters(), request)
    }

    pub fn check_known(&self, request: &Incoming, document: &str, kind: RequestType) -> Answer {
        policy::check_known(&self.store(), &self.filters(), request, document, kind)
    }

    pub fn check_popup(&self, opener: &str, url: &str) -> Answer {
        policy::check_popup(&self.store(), &self.filters(), opener, url)
    }

    fn page_filters(&self, document: &str) -> Arc<PageFilters> {
        let key = document.split('#').next().unwrap_or(document);
        if let Some(found) = lock(&self.pages).get(key) {
            return found.clone();
        }
        let found = Arc::new(self.filters().page(key));
        let mut pages = lock(&self.pages);
        if pages.len() >= 100 {
            pages.clear();
        }
        pages.insert(key.into(), found.clone());
        found
    }

    pub fn frame(&self, frame: &Location) -> FramePlan {
        let found = self.page_filters(&frame.document());
        policy::frame_plan(&self.store(), &self.filters(), frame, &found)
    }

    /// Selectors to hide in a frame for classes and IDs that occur in it.
    pub fn generic(&self, frame: &Location, classes: &[String], ids: &[String]) -> Vec<String> {
        let found = self.page_filters(&frame.document());
        if found.no_generic {
            return Vec::new();
        }
        self.filters().generic(classes, ids, &found.exceptions)
    }

    /// The script to register in every WebView, under names that pages cannot guess.
    pub fn page_script(bridge: &str, token: &str) -> String {
        page_script("all", bridge, token, [0; 2], scriptlet_library())
    }

    /// The same in two parts, for engines where scripts can run apart from those of the page. The
    /// first one has to run among the scripts of the page, and before the second one. The key is random.
    pub fn page_scripts(bridge: &str, key: [u32; 2]) -> (String, String) {
        (page_script("page", "", "", key, scriptlet_library()), page_script("own", bridge, "", key, ""))
    }

    // ---- Filter lists ----

    /// Whether a list is on: the user's choice, or uBO's default including regional lists.
    fn is_on(&self, store: &Store, list: &ListInfo) -> bool {
        match store.get(LIST, &list.id) {
            Some(v) => v["on"] == true,
            None => list.default_on || list.languages.iter().any(|l| self.languages.contains(l)),
        }
    }

    /// All lists: those of the catalogue, then those the user added.
    fn all_lists(&self) -> Vec<(ListInfo, bool)> {
        let store = self.store();
        let mut all = self.catalogue();
        let custom: Vec<ListInfo> = store
            .records()
            .list(LIST)
            .filter(|(id, _)| id.starts_with("https://") && !all.iter().any(|l| l.id == *id))
            .map(|(id, v)| {
                let mut info = ListInfo::custom(id);
                if let Some(title) = v["title"].as_str() {
                    info.title = title.into();
                }
                info
            })
            .collect();
        all.extend(custom);
        all.into_iter().map(|l| (l.clone(), self.is_on(&store, &l))).collect()
    }

    pub fn list_status(&self) -> Vec<ListStatus> {
        let states = lock(&self.lists).clone();
        self.all_lists()
            .into_iter()
            .map(|(mut info, on)| {
                let state = states.get(&info.id).cloned().unwrap_or_default();
                if info.group == "custom" && info.title == info.id {
                    info.title = state.title.clone().unwrap_or(info.title);
                }
                ListStatus {
                    downloaded: !state.digest.is_empty(),
                    checked_ms: state.checked_ms,
                    changed_ms: state.changed_ms,
                    error: state.error,
                    info,
                    on,
                }
            })
            .collect()
    }

    fn list_path(&self, id: &str) -> PathBuf {
        self.directory.join("lists").join(format!("{}.txt", digest(&[id.as_bytes()])))
    }

    /// Downloads the lists that are due (all of them if `force`), and compiles the filters again if
    /// anything changed. Takes a while.
    pub fn update_lists(&self, http: &dyn Http, force: bool) -> UpdateReport {
        let _guard = lock(&self.updating);
        let mut report = UpdateReport::default();
        self.update_catalogue(http, force, &mut report);
        for (list, on) in self.all_lists() {
            if !on {
                continue;
            }
            let mut state = lock(&self.lists).get(&list.id).cloned().unwrap_or_default();
            let present = !state.digest.is_empty() && self.list_path(&list.id).exists();
            let wait = if state.error.is_some() { RETRY_HOURS } else { u64::from(state.expires_hours) };
            if !force && present && state.checked_ms + wait * HOUR_MS > now_ms() {
                continue;
            }
            match self.download_list(http, &list, &mut state, present) {
                Ok(true) => report.updated.push(list.id.clone()),
                Ok(false) => {}
                Err(e) => {
                    state.error = Some(e.clone());
                    report.errors.insert(list.id.clone(), e);
                }
            }
            state.checked_ms = now_ms();
            lock(&self.lists).insert(list.id.clone(), state);
        }
        self.save_list_states();
        self.compile_if_needed();
        report
    }

    fn save_list_states(&self) {
        let states = serde_json::to_vec(&*lock(&self.lists)).unwrap_or_default();
        if let Err(e) = write_file(&self.directory.join("lists/state.json"), &states) {
            lock(&self.notices).push(format!("Cannot save the state of the filter lists: {e}"));
        }
    }

    fn update_catalogue(&self, http: &dyn Http, force: bool, report: &mut UpdateReport) {
        const URL: &str = "https://ublockorigin.github.io/uAssetsCDN/ublock/assets.json";
        let mut state = lock(&self.lists).get(CATALOGUE).cloned().unwrap_or_default();
        if !force && state.checked_ms + 13 * 24 * HOUR_MS > now_ms() {
            return;
        }
        let result = fetch(http, URL, "").and_then(|f| {
            let text = f.map(|(text, _)| text).unwrap_or_default();
            let lists = lists::parse_catalogue(&text)?;
            // A catalogue that lost most of its lists is a mistake.
            if lists.len() < 20 {
                return Err("the catalogue is incomplete".into());
            }
            write_file(&self.directory.join("lists").join(CATALOGUE), text.as_bytes()).map_err(|e| e.to_string())?;
            *self.catalogue.write().unwrap_or_else(PoisonError::into_inner) = lists;
            Ok(())
        });
        state.checked_ms = now_ms();
        state.error = result.err();
        if let Some(e) = &state.error {
            report.errors.insert(CATALOGUE.into(), e.clone());
        }
        lock(&self.lists).insert(CATALOGUE.into(), state);
    }

    /// Returns whether the content changed.
    fn download_list(&self, http: &dyn Http, list: &ListInfo, state: &mut ListState, present: bool) -> Result<bool, String> {
        // The minified variants need only one request, as they have no included files.
        let (mut urls, others): (Vec<&String>, Vec<&String>) = list.urls.iter().partition(|u| u.ends_with(".min.txt"));
        urls.extend(others);
        let mut error = String::from("no address");
        for url in urls {
            let tag = if present && *url == state.url { state.tag.as_str() } else { "" };
            let (text, tag) = match fetch(http, url, tag) {
                Ok(Some(found)) => found,
                Ok(None) => {
                    state.error = None;
                    return Ok(false);
                }
                Err(e) => {
                    error = e;
                    continue;
                }
            };
            if !lists::is_plausible(&text) {
                error = "this is not a filter list".into();
                continue;
            }
            let header = lists::metadata(&text);
            let mut files = HashMap::from([(url.clone(), text)]);
            let text = loop {
                match lists::expand(url, &files) {
                    Expanded::Done(text) => break Ok(text),
                    Expanded::Missing(more) => {
                        let part = more.into_iter().try_for_each(|u| {
                            let (text, _) = fetch(http, &u, "")?.ok_or("empty answer")?;
                            files.insert(u, text);
                            Ok::<_, String>(())
                        });
                        if let Err(e) = part {
                            break Err(e);
                        }
                    }
                }
            };
            let text = match text {
                Ok(text) => text,
                Err(e) => {
                    error = e;
                    continue;
                }
            };
            let digest = digest(&[text.as_bytes()]);
            let changed = digest != state.digest || !present;
            if changed {
                write_file(&self.list_path(&list.id), text.as_bytes()).map_err(|e| e.to_string())?;
            }
            *state = ListState {
                url: url.clone(),
                tag,
                title: header.title,
                checked_ms: 0,
                changed_ms: if changed { now_ms() } else { state.changed_ms },
                expires_hours: header.expires_hours.unwrap_or(DEFAULT_EXPIRY_HOURS),
                digest,
                error: None,
            };
            return Ok(changed);
        }
        Err(error)
    }

    /// Digest of everything that goes into the compiled filters.
    fn filter_inputs(&self) -> String {
        let states = lock(&self.lists).clone();
        let mut parts: Vec<Vec<u8>> = vec![compiler_version().into_bytes()];
        for (list, on) in self.all_lists() {
            if let (true, Some(state)) = (on, states.get(&list.id)) {
                parts.push(format!("{} {} {}", list.id, list.title, state.digest).into_bytes());
            }
        }
        parts.push(self.store().user_filters().into_bytes());
        digest(&parts.iter().map(Vec::as_slice).collect::<Vec<_>>())
    }

    pub fn needs_compiling(&self) -> bool {
        *lock(&self.compiled) != self.filter_inputs()
    }

    /// Some lists that are on were never downloaded.
    pub fn is_missing_lists(&self) -> bool {
        self.list_status().iter().any(|l| l.on && !l.downloaded)
    }

    /// Compiles the filters if the lists, their selection or the user's filters changed. Takes up
    /// to a few seconds; pages can be loaded with the old filters meanwhile.
    pub fn compile_if_needed(&self) -> bool {
        // Not two at the same time.
        let mut compiled = lock(&self.compiled);
        let inputs = self.filter_inputs();
        if *compiled == inputs {
            return false;
        }
        let texts: Vec<(ListInfo, String)> = self
            .all_lists()
            .into_iter()
            .filter(|(_, on)| *on)
            .filter_map(|(l, _)| Some((l.clone(), fs::read_to_string(self.list_path(&l.id)).ok()?)))
            .collect();
        let user_filters = lists::prune(&self.store().user_filters());
        let mut sources: Vec<Source> = texts
            .iter()
            .map(|(l, text)| Source { id: &l.id, title: &l.title, text, trusted: l.is_trusted() })
            .collect();
        sources.push(Source { id: USER_FILTERS, title: "My filters", text: &user_filters, trusted: false });
        let filters = Filters::compile(&sources);
        let mut data = format!("{inputs} {}\n", compiler_version()).into_bytes();
        data.extend(filters.serialize());
        if let Err(e) = write_file(&self.directory.join("filters.bin"), &data) {
            lock(&self.notices).push(format!("Cannot save the compiled filters: {e}"));
        }
        *self.filters.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(filters);
        lock(&self.pages).clear();
        *compiled = inputs;
        true
    }

    // ---- Synchronisation ----

    /// Runs something with the storage of an account, and keeps what was requested for the user.
    fn with_storage<T>(&self, http: &dyn Http, f: impl FnOnce(&dyn Http) -> Result<T, EngineError>) -> Result<T, EngineError> {
        let recorder = Recorder::new(http);
        let result = f(&recorder);
        *lock(&self.requests) = recorder.into_lines();
        result
    }

    /// What the last method of synchronisation has requested, and the answers, for the user.
    pub fn sync_requests(&self) -> Vec<String> {
        lock(&self.requests).clone()
    }

    /// The calendars or address books of an account.
    pub fn sync_places(&self, http: &dyn Http, account: &Account) -> Result<Vec<calendar::Found>, EngineError> {
        self.with_storage(http, |http| Ok(calendar::list(http, account)?))
    }

    /// Connects to the vault of an account, or creates one if there is none.
    pub fn sync_connect(&self, http: &dyn Http, account: &Account, password: &str) -> Result<Connected, EngineError> {
        self.with_storage(http, |http| {
            let mut account = account.clone();
            if matches!(account.kind, Kind::CalDav | Kind::CardDav) {
                account.url = calendar::find(http, &account, VAULT_FILE)?;
            }
            let storage = account.open(http)?;
            let (exists, listed) = match storage.list() {
                Ok(files) => (true, files.iter().any(|f| f.name == VAULT_FILE)),
                Err(StorageError::NotFound(_)) => (false, false),
                Err(e) => return Err(e.into()),
            };
            // Better ask for the file itself, too: creating a second vault would be worse.
            let file = match storage.get(VAULT_FILE) {
                Ok(content) => String::from_utf8(content).ok().filter(|f| listed || Vault::info(f).is_ok()).map_or(Err(VaultError::Damaged), |f| Ok(Some(f))),
                Err(StorageError::NotFound(_)) => Ok(None),
                // Not every server calls it "not found".
                Err(StorageError::Refused(_) | StorageError::Status(..)) if !listed => Ok(None),
                Err(e) => return Err(e.into()),
            };
            let (vault, created) = match file {
                Ok(Some(file)) => (Vault::open(&file, password)?, false),
                // A page that says that there is nothing.
                Err(_) | Ok(None) if !listed => {
                    let (vault, file) = Vault::create(Some(password))?;
                    if !exists {
                        storage.prepare()?;
                    }
                    storage.create(VAULT_FILE, file.as_bytes()).map_err(|e| if e == StorageError::Exists { EngineError::Busy } else { e.into() })?;
                    // Another device could have been as fast.
                    if storage.get(VAULT_FILE)? != file.as_bytes() {
                        return Err(EngineError::Busy);
                    }
                    (vault, true)
                }
                Err(e) => return Err(e.into()),
                Ok(None) => return Err(VaultError::Damaged.into()),
            };
            if lock(&self.sync).join(&vault) {
                self.store_mut().forget_others();
            }
            self.unsaved.store(true, Ordering::Release);
            Ok(Connected { key: vault.to_key().to_string(), created, url: account.url })
        })
    }

    /// Replaces the password. Devices that have joined already are not affected.
    pub fn sync_change_password(&self, http: &dyn Http, account: &Account, key: &str, password: Option<&str>) -> Result<(), EngineError> {
        self.with_storage(http, |http| {
            let file = Vault::from_key(key)?.file(password)?;
            let storage = account.open(http)?;
            storage.put(VAULT_FILE, file.as_bytes())?;
            if storage.get(VAULT_FILE)? != file.as_bytes() {
                return Err(StorageError::Altered.into());
            }
            Ok(())
        })
    }

    /// Exchanges changes with the server.
    pub fn sync(&self, http: &dyn Http, account: &Account, key: &str) -> Result<SyncReport, EngineError> {
        self.with_storage(http, |http| self.exchange(http, account, key))
    }

    fn exchange(&self, http: &dyn Http, account: &Account, key: &str) -> Result<SyncReport, EngineError> {
        let vault = Vault::from_key(key)?;
        let storage = account.open(http)?;
        let Ok(_guard) = self.exchanging.try_lock() else { return Err(EngineError::Busy) };
        let mut report = SyncReport::default();
        let gone = |e| if matches!(e, StorageError::NotFound(_)) { EngineError::NoVault } else { e.into() };
        let files = storage.list().map_err(gone)?;
        if !files.iter().any(|f| f.name == VAULT_FILE) {
            // Some servers need a while until they list new files. So this is only an error if it
            // stays like this.
            storage.get(VAULT_FILE).map_err(gone)?;
            if lock(&self.sync).has_uploaded_before(now_ms().saturating_sub(HOUR_MS)) {
                report.errors.push("the server does not list the files it has".into());
            }
        }
        let own = vault::file_name(&self.device);
        if lock(&self.sync).is_new() && files.iter().any(|f| f.name == own) {
            let content = storage.get(&own)?;
            lock(&self.sync).resume(&vault, &self.device, &content);
        }
        // Not in the loop header, where the lock would be held until the end of the loop.
        let wanted = lock(&self.sync).wanted(&files, &self.device);
        for name in wanted {
            let Some(file) = files.iter().find(|f| f.name == name) else { continue };
            let content = match storage.get(&name) {
                Ok(c) => c,
                // Deleted in the meantime.
                Err(StorageError::NotFound(_)) => continue,
                Err(e) => return Err(e.into()),
            };
            match self.receive(&vault, file, &content) {
                Ok(changed) => report.changed.extend(changed),
                // The vault itself changed: nothing else would work.
                Err(SyncError::Vault(VaultError::OtherVault | VaultError::OtherEpoch)) if name == VAULT_FILE => return Err(EngineError::Replaced),
                Err(SyncError::Vault(e)) if name == VAULT_FILE => return Err(e.into()),
                Err(e) => report.errors.push(format!("{name}: {e}")),
            }
        }
        report.changed.sort();
        report.changed.dedup();

        let now = now_ms();
        // Changes the user makes during the upload belong to the next one.
        let (outgoing, before) = {
            let sync = lock(&self.sync);
            (sync.outgoing(&vault, &self.store(), &self.device, &files, now), sync.changes())
        };
        if let Some((name, content)) = outgoing {
            // Our changes have to be on disk before others see them, or a crash could make this
            // device use the same time stamps again for something else.
            self.unsaved.store(true, Ordering::Release);
            let _ = self.save();
            let pause = lock(&self.sync).pause_ms(now);
            std::thread::sleep(Duration::from_millis(pause));
            storage.put(&name, &content)?;
            let mut sync = lock(&self.sync);
            sync.uploaded(now_ms(), before);
            report.uploaded = true;
        }
        let obsolete = lock(&self.sync).obsolete(&files, now);
        for name in obsolete {
            let _ = storage.delete(&name);
        }
        report.read_only = lock(&self.sync).is_read_only();
        self.unsaved.store(true, Ordering::Release);
        if let Err(e) = self.save() {
            report.errors.push(format!("cannot save: {e}"));
        }
        Ok(report)
    }

    fn receive(&self, vault: &Vault, file: &RemoteFile, content: &[u8]) -> Result<Vec<String>, SyncError> {
        let mut sync = lock(&self.sync);
        let changed = sync.received(vault, &mut self.store_mut(), file, content, now_ms())?;
        self.unsaved.store(true, Ordering::Release);
        Ok(changed)
    }

    /// The kind of this device, and what it shares with which others.
    pub fn sharing(&self) -> Value {
        Sharing::of(self.store().records()).describe()
    }

    /// Tells once what kind of device this is, for example `android-phone`. Later calls have no
    /// effect, because some devices can be folded.
    pub fn set_kind(&self, kind: &str) -> Result<(), String> {
        let mut store = self.store_mut();
        if Sharing::is_kind_known(store.records()) {
            return Ok(());
        }
        store.apply(&[Sharing::kind_change(kind)], now_ms())?;
        drop(store);
        self.unsaved.store(true, Ordering::Release);
        Ok(())
    }

    /// Chooses with which devices a group of records is shared. Returns what changed on this one.
    pub fn share(&self, group: &str, share: Share) -> Result<Vec<String>, String> {
        let uploaded = lock(&self.sync).uploaded_ms();
        let mut store = self.store_mut();
        let new = Sharing::of(store.records()).with(group, share).ok_or("unknown group")?;
        let changed = store.share(&new, group, share, now_ms(), uploaded);
        drop(store);
        // What others get from this device is different now.
        lock(&self.sync).changed();
        self.unsaved.store(true, Ordering::Release);
        Ok(changed)
    }

    /// Other devices with the time of their last upload.
    pub fn sync_devices(&self) -> Value {
        let store = self.store();
        let devices: Vec<Value> = lock(&self.sync)
            .devices()
            .map(|(id, written)| json!({"id": id, "written_ms": written, "about": store.records().get("device", id)}))
            .collect();
        Value::Array(devices)
    }

    /// Whether changes of the user are waiting to be uploaded.
    pub fn sync_pending(&self) -> bool {
        lock(&self.sync).has_pending()
    }
}

fn load_store(directory: &Path, device: &str, notices: &mut Vec<String>) -> Store {
    for name in ["records.jsonl", "records.old.jsonl"] {
        let path = directory.join(name);
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => {
                notices.push(format!("Cannot read {name}: {e}"));
                continue;
            }
        };
        match Store::load(&text, device) {
            Ok(mut store) => {
                store.expire_tombstones(now_ms());
                return store;
            }
            Err(e) => {
                let aside = format!("{name}.damaged-{}", now_ms());
                notices.push(format!("The settings could not be read ({e}). The file is kept as {aside}."));
                let _ = fs::rename(&path, directory.join(aside));
            }
        }
    }
    Store::new(device)
}

/// Compiled filters can only be read by the program that wrote them.
fn compiler_version() -> String {
    format!("{}-{}", env!("CARGO_PKG_VERSION"), digest(&[scriptlet_library().as_bytes(), b"1"]))
}

fn load_filters(data: &[u8]) -> Option<(String, Filters)> {
    let end = data.iter().position(|b| *b == b'\n')?;
    let (inputs, version) = std::str::from_utf8(&data[..end]).ok()?.split_once(' ')?;
    if version != compiler_version() {
        return None;
    }
    Some((inputs.into(), Filters::deserialize(&data[end + 1..])?))
}

/// Downloads a text. `None` if it still has the given tag.
fn fetch(http: &dyn Http, url: &str, tag: &str) -> Result<Option<(String, String)>, String> {
    let mut url = url.to_string();
    for _ in 0..5 {
        if !url.starts_with("https://") {
            return Err("not a secure address".into());
        }
        let mut request = HttpRequest { method: "GET", url: url.clone(), limit: MAX_LIST, ..HttpRequest::default() };
        if !tag.is_empty() {
            request.headers.push(("If-None-Match".into(), tag.into()));
        }
        let response = http.send(&request)?;
        match response.status {
            200 => {
                let tag = response.header("ETag").unwrap_or("").to_string();
                return Ok(Some((String::from_utf8_lossy(&response.body).into_owned(), tag)));
            }
            304 if !tag.is_empty() => return Ok(None),
            301 | 302 | 303 | 307 | 308 => {
                let target = response.header("Location").ok_or("redirect to nowhere")?;
                url = match target.strip_prefix('/') {
                    Some(path) if !path.starts_with('/') => {
                        let host = url["https://".len()..].split('/').next().unwrap_or("");
                        format!("https://{host}/{path}")
                    }
                    _ => target.to_string(),
                };
            }
            status => return Err(format!("the server answered with status {status}")),
        }
    }
    Err("too many redirects".into())
}

fn page_script(part: &str, bridge: &str, token: &str, key: [u32; 2], scriptlets: &str) -> String {
    include_str!("../resources/page.js")
        .replace("@PART@", part)
        .replace("@BRIDGE@", bridge)
        .replace("@TOKEN@", token)
        .replace("@KEY0@", &key[0].to_string())
        .replace("@KEY1@", &key[1].to_string())
        .replace("@SCRIPTLETS@", scriptlets)
}

/// Whether a changed collection means that the filters have to be compiled again.
pub fn affects_filters(collections: &[String]) -> bool {
    collections.iter().any(|c| c == LIST || c == USER_FILTER)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::SWITCH;
    use crate::storage::HttpResponse;
    use crate::webdav::tests::{Server, URL};
    use std::cell::RefCell;

    struct Directory(PathBuf);

    impl Directory {
        fn new() -> Self {
            let d = std::env::temp_dir().join(format!("browser-core-test-{}", vault::new_device_id()));
            fs::create_dir_all(&d).unwrap();
            Self(d)
        }

        fn open(&self) -> Engine {
            Engine::open(&self.0, &["de".into()]).unwrap()
        }
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Serves files with ETags, and 404 for everything else.
    #[derive(Default)]
    struct Web {
        files: BTreeMap<String, String>,
        log: RefCell<Vec<String>>,
    }

    impl Http for Web {
        fn send(&self, r: &HttpRequest) -> Result<HttpResponse, String> {
            let Some(text) = self.files.get(&r.url) else {
                return Ok(HttpResponse { status: 404, ..HttpResponse::default() });
            };
            let tag = digest(&[text.as_bytes()]);
            let unchanged = r.headers.contains(&("If-None-Match".into(), tag.clone()));
            self.log.borrow_mut().push(format!("{} {}", if unchanged { 304 } else { 200 }, r.url));
            Ok(HttpResponse {
                status: if unchanged { 304 } else { 200 },
                headers: vec![("etag".into(), tag)],
                body: if unchanged { Vec::new() } else { text.clone().into_bytes() },
            })
        }
    }

    fn switch(key: &str, value: impl Into<Value>) -> [Change; 1] {
        [Change::new(SWITCH, key, value)]
    }

    fn blocks(e: &Engine, url: &str) -> bool {
        e.check(&Incoming { page: "https://page.example/", url, method: "GET", main_frame: false, headers: "" }).block
    }

    #[test]
    fn remembers_changes() {
        let d = Directory::new();
        let e = d.open();
        let device = e.device().to_string();
        e.apply(&switch("cookies: x.example", "allow")).unwrap();
        e.save().unwrap();
        e.apply_temporarily(&switch("cookies: y.example", "allow")).unwrap();
        e.save().unwrap();
        let e = d.open();
        assert_eq!(e.device(), device);
        assert_eq!(e.plan("https://x.example/").cookies, "allow");
        assert_eq!(e.plan("https://y.example/").cookies, "session");
        assert!(e.take_notices().is_empty());
    }

    #[test]
    fn damaged_records() {
        let d = Directory::new();
        let e = d.open();
        e.apply(&switch("cookies: x.example", "allow")).unwrap();
        e.save().unwrap();
        e.apply(&switch("cookies: y.example", "allow")).unwrap();
        e.save().unwrap();
        fs::write(d.0.join("records.jsonl"), "{\"format\":\"browser-rec").unwrap();
        let e = d.open();
        // The version before the last change is still there.
        assert_eq!(e.plan("https://x.example/").cookies, "allow");
        assert_eq!(e.take_notices().len(), 1);
        assert!(fs::read_dir(&d.0).unwrap().any(|f| f.unwrap().file_name().to_string_lossy().contains("damaged")));
    }

    #[test]
    fn list_updates() {
        let d = Directory::new();
        let e = d.open();
        assert!(e.is_missing_lists());
        let custom = "https://lists.example/mine.txt";
        let defaults: Vec<Change> = e
            .list_status()
            .iter()
            .filter(|l| l.on)
            .map(|l| Change::new(LIST, l.info.id.as_str(), json!({"on": false})))
            .collect();
        assert!(defaults.iter().any(|c| c.key == "easylist") && defaults.iter().any(|c| c.key == "DEU-0"));
        e.apply(&defaults).unwrap();
        e.apply(&[Change::new(LIST, custom, json!({"on": true}))]).unwrap();
        e.set_user_filters("||own.example^");

        let mut web = Web::default();
        web.files.insert(custom.into(), "! Title: Mine\n! Expires: 2 days\n||ads.example^\n!#include part.txt\n".into());
        web.files.insert("https://lists.example/part.txt".into(), "||more.example^".into());
        let r = e.update_lists(&web, false);
        assert_eq!(r.updated, [custom]);
        assert_eq!(r.errors.keys().collect::<Vec<_>>(), [CATALOGUE]);
        for url in ["https://ads.example/", "https://more.example/", "https://own.example/"] {
            assert!(blocks(&e, url), "{url}");
        }
        assert_eq!(e.list_status().last().unwrap().info.title, "Mine");
        assert!(!e.is_missing_lists() && !e.needs_compiling());

        // Not due yet; then unchanged; then changed.
        let count = web.log.borrow().len();
        assert_eq!(e.update_lists(&web, false).updated.len(), 0);
        assert_eq!(web.log.borrow().len(), count);
        assert!(e.update_lists(&web, true).updated.is_empty());
        assert_eq!(web.log.borrow().last().unwrap(), &format!("304 {custom}"));
        web.files.insert(custom.into(), "||changed.example^".into());
        assert_eq!(e.update_lists(&web, true).updated, [custom]);
        assert!(blocks(&e, "https://changed.example/") && !blocks(&e, "https://ads.example/"));

        // An error page does not replace the list.
        web.files.insert(custom.into(), "<html>Log in</html>".into());
        assert!(e.update_lists(&web, true).errors.contains_key(custom));
        assert!(blocks(&e, "https://changed.example/"));

        // The compiled filters are used after a restart, and compiled again after a change.
        e.save().unwrap();
        let e = d.open();
        assert!(blocks(&e, "https://changed.example/") && !e.needs_compiling());
        e.apply(&[Change::new(LIST, custom, json!({"on": false}))]).unwrap();
        assert!(e.compile_if_needed() && !blocks(&e, "https://changed.example/") && blocks(&e, "https://own.example/"));
        fs::write(d.0.join("filters.bin"), "garbage\n").unwrap();
        assert!(d.open().needs_compiling());
    }

    #[test]
    fn redirected_lists() {
        struct Redirects;
        impl Http for Redirects {
            fn send(&self, r: &HttpRequest) -> Result<HttpResponse, String> {
                let to = |l: &str| Ok(HttpResponse { status: 302, headers: vec![("Location".into(), l.into())], body: Vec::new() });
                match r.url.as_str() {
                    "https://a.example/x" => to("/y"),
                    "https://a.example/y" => to("https://b.example/z"),
                    "https://b.example/z" => Ok(HttpResponse { status: 200, headers: Vec::new(), body: b"ok".to_vec() }),
                    "https://down.example/" => to("http://a.example/"),
                    other => to(other),
                }
            }
        }
        assert_eq!(fetch(&Redirects, "https://a.example/x", "").unwrap().unwrap().0, "ok");
        assert!(fetch(&Redirects, "https://down.example/", "").is_err());
        assert!(fetch(&Redirects, "https://loop.example/", "").is_err());
    }

    fn webdav() -> Account {
        Account { kind: Kind::WebDav, url: URL.into(), user: "u".into(), password: "p".into() }
    }

    const PASSWORD: &str = "password 123";

    /// Two devices that find nothing on a new server.
    fn synchronise(http: &dyn Http, account: &Account) {
        let (d1, d2) = (Directory::new(), Directory::new());
        let (a, b) = (d1.open(), d2.open());
        // An unsuitable password is noticed before anything is created.
        assert_eq!(a.sync_connect(http, account, "short"), Err(VaultError::WeakPassword.into()));
        let Connected { key, created, url } = a.sync_connect(http, account, PASSWORD).unwrap();
        assert!(created);
        let account = &Account { url, ..account.clone() };
        let wrong = b.sync_connect(http, account, "password 124").unwrap_err();
        assert!(wrong == VaultError::WrongPassword.into() && wrong.to_string().contains("another one"));
        let joined = b.sync_connect(http, account, PASSWORD).unwrap();
        assert!(!joined.created && joined.key == key);

        a.apply(&switch("cookies: x.example", "allow")).unwrap();
        b.apply(&switch("cookies: y.example", "allow")).unwrap();
        assert!(a.sync(http, account, &key).unwrap().uploaded);
        let r = b.sync(http, account, &key).unwrap();
        assert_eq!((r.changed.as_slice(), r.uploaded, r.errors.len()), (["switch".to_string()].as_slice(), true, 0));
        a.sync(http, account, &key).unwrap();
        assert!(!a.sync_pending());
        for e in [&a, &b] {
            assert_eq!(e.plan("https://x.example/").cookies, "allow");
            assert_eq!(e.plan("https://y.example/").cookies, "allow");
        }
        // Nothing to do, also after a restart.
        assert_eq!(a.sync(http, account, &key).unwrap(), SyncReport::default());
        assert_eq!(d1.open().sync(http, account, &key).unwrap(), SyncReport::default());
        assert_eq!(a.sync_devices().as_array().unwrap().len(), 1);
        assert!(!a.sync_requests().is_empty() && !format!("{:?}", a.sync_requests()).contains("dTpw"));

        a.sync_change_password(http, account, &key, Some("password 789")).unwrap();
        assert!(b.sync_connect(http, account, PASSWORD).is_err());
        assert!(b.sync(http, account, &key).unwrap().errors.is_empty());
        assert_eq!(b.sync_connect(http, account, "password 789").unwrap().key, key);
        // Although b starts anew, others do not take its file for an old one.
        b.apply(&switch("cookies: z.example", "allow")).unwrap();
        b.sync(http, account, &key).unwrap();
        assert!(a.sync(http, account, &key).unwrap().errors.is_empty());
        assert_eq!(a.plan("https://z.example/").cookies, "allow");
    }

    #[test]
    fn synchronises_with_servers() {
        for simple in [false, true] {
            let server = Server { simple, ..Server::default() };
            synchronise(&server, &webdav());
            // The server never sees anything readable.
            for (name, (_, data)) in server.files.borrow().iter() {
                assert!(!data.windows(7).any(|w| w == b"example"), "{name}");
            }
        }
        // At the top, where no directory can be created.
        synchronise(&Server::default(), &Account { url: "https://dav.example".into(), ..webdav() });
        for kind in [Kind::CalDav, Kind::CardDav] {
            synchronise(&crate::calendar::tests::server(), &crate::calendar::tests::account(kind));
        }
    }

    #[test]
    fn synchronises_with_folders() {
        synchronise(&crate::storage::tests::Files::default(), &Account { kind: Kind::Folder, url: "content://x/tree/1".into(), ..Account::default() });
    }

    /// Fails at a certain request.
    struct Unreliable<'a>(&'a Server, &'static str, &'static str);

    impl Http for Unreliable<'_> {
        fn send(&self, r: &HttpRequest) -> Result<HttpResponse, String> {
            if r.method == self.1 && r.url.ends_with(self.2) { Err("connection lost".into()) } else { self.0.send(r) }
        }
    }

    #[test]
    fn a_lost_connection_never_replaces_a_vault() {
        let (d1, d2) = (Directory::new(), Directory::new());
        let (a, b, server) = (d1.open(), d2.open(), Server { simple: true, ..Server::default() });
        a.sync_connect(&server, &webdav(), PASSWORD).unwrap();
        server.hidden.borrow_mut().insert("/files/me/sync/vault.json".into());
        let before = server.files.borrow().clone();
        for (method, url) in [("PROPFIND", "/"), ("GET", "vault.json"), ("PUT", "vault.json")] {
            let result = b.sync_connect(&Unreliable(&server, method, url), &webdav(), PASSWORD);
            assert!(result.is_ok_and(|c| !c.created) == (method == "PUT"), "{method}");
            assert_eq!(*server.files.borrow(), before);
        }
        // While creating one, it can be tried again.
        let server = Server::default();
        for (method, url) in [("MKCOL", "/me/"), ("PUT", "vault.json")] {
            assert!(b.sync_connect(&Unreliable(&server, method, url), &webdav(), PASSWORD).is_err());
        }
        assert!(b.sync_connect(&server, &webdav(), PASSWORD).unwrap().created);
    }

    #[test]
    fn new_files_can_be_listed_late() {
        let d = Directory::new();
        let (a, server) = (d.open(), Server::default());
        server.hidden.borrow_mut().insert("/files/me/sync/vault.json".into());
        let c = a.sync_connect(&server, &webdav(), PASSWORD).unwrap();
        assert!(a.sync(&server, &webdav(), &c.key).unwrap().uploaded);
        // Trying again does not create another one.
        assert!(!a.sync_connect(&server, &webdav(), PASSWORD).unwrap().created);
    }

    #[test]
    fn disappeared_or_replaced_vaults() {
        let (d1, d2) = (Directory::new(), Directory::new());
        let (a, b, server) = (d1.open(), d2.open(), Server::default());
        let c = a.sync_connect(&server, &webdav(), PASSWORD).unwrap();
        a.sync(&server, &webdav(), &c.key).unwrap();
        server.files.borrow_mut().clear();
        assert_eq!(a.sync(&server, &webdav(), &c.key), Err(EngineError::NoVault));
        server.directories.borrow_mut().clear();
        assert_eq!(a.sync(&server, &webdav(), &c.key), Err(EngineError::NoVault));
        b.sync_connect(&server, &webdav(), PASSWORD).unwrap();
        assert_eq!(a.sync(&server, &webdav(), &c.key), Err(EngineError::Replaced));
        let again = a.sync_connect(&server, &webdav(), PASSWORD).unwrap();
        assert!(!again.created && again.key != c.key && a.sync(&server, &webdav(), &again.key).unwrap().uploaded);
    }

    #[test]
    fn devices_choose_what_they_share() {
        let (d1, d2) = (Directory::new(), Directory::new());
        let (a, b, server) = (d1.open(), d2.open(), Server::default());
        a.set_kind("android-phone").unwrap();
        b.set_kind("android-tablet").unwrap();
        b.set_kind("android-phone").unwrap();
        assert_eq!(b.sharing()["kind"], "android-tablet");
        b.share("sites", Share::Off).unwrap();
        a.apply(&switch("cookies: x.example", "allow")).unwrap();
        a.apply(&switch("zoom: x.example", "120")).unwrap();
        a.apply(&[Change::new("setting", "home", "h")]).unwrap();
        let key = a.sync_connect(&server, &webdav(), PASSWORD).unwrap().key;
        a.sync(&server, &webdav(), &key).unwrap();
        b.sync_connect(&server, &webdav(), PASSWORD).unwrap();
        assert_eq!(b.sync(&server, &webdav(), &key).unwrap().changed, ["setting"]);
        assert_eq!(b.store().rules_text(), "");
        assert_eq!(b.share("sites", Share::All).unwrap(), ["switch"]);
        assert_eq!(b.store().rules_text(), "cookies: x.example allow\n");
        assert!(b.share("nonsense", Share::All).is_err());
        // What is only kept for others does not belong into an export.
        b.share("sites", Share::Off).unwrap();
        assert!(!b.store().export().contains("local/") && b.store().save().contains("local/others/"));
    }

    /// Each upload costs requests, so there has to be a reason for it.
    #[test]
    fn only_what_is_shared_waits_for_an_upload() {
        let (d, server) = (Directory::new(), Server::default());
        let a = d.open();
        a.set_kind("android-phone").unwrap();
        a.share("sites", Share::Off).unwrap();
        let key = a.sync_connect(&server, &webdav(), PASSWORD).unwrap().key;
        let uploaded = || a.sync(&server, &webdav(), &key).unwrap().uploaded;
        assert!(a.sync_pending() && uploaded() && !a.sync_pending());

        a.apply(&switch("cookies: x.example", "allow")).unwrap();
        a.apply(&[Change::new("local/x", "y", 1)]).unwrap();
        a.apply_temporarily(&switch("zoom: x.example", "120")).unwrap();
        a.set_user_filters("");
        assert!(!a.sync_pending() && !uploaded());
        // They are saved nevertheless.
        assert_eq!(a.store().rules_text(), "cookies: x.example allow\n");

        a.keep_temporary();
        assert!(a.sync_pending() && uploaded() && !a.sync_pending());
        a.apply(&[Change::new("setting", "home", "h")]).unwrap();
        assert!(a.sync_pending() && uploaded());
        // The same value again is no change.
        a.apply(&[Change::new("setting", "home", "h")]).unwrap();
        a.import("{\"format\":\"browser-records\",\"major\":1}\n", false, true).unwrap();
        assert!(!a.sync_pending());
        a.apply(&[Change::new("setting", "home", Value::Null)]).unwrap();
        assert!(a.sync_pending() && uploaded());
        // Now others should get what they did not get before.
        a.share("sites", Share::All).unwrap();
        assert!(a.sync_pending() && uploaded() && !a.sync_pending());
    }

    #[test]
    fn page_script_is_complete() {
        let s = Engine::page_script("b1", "t1");
        assert!(!s.contains("@BRIDGE@") && !s.contains("@TOKEN@") && !s.contains("@SCRIPTLETS@"));
        assert!(s.contains("function setConstant(") && s.contains("window['b1']"));
    }

    #[test]
    fn page_scripts_are_two_halves() {
        let (page, own) = Engine::page_scripts("b1", [7, 8]);
        for s in [&page, &own] {
            assert!(!s.contains('@') || !["@PART@", "@BRIDGE@", "@TOKEN@", "@KEY0@", "@KEY1@", "@SCRIPTLETS@"].iter().any(|n| s.contains(n)));
        }
        assert!(page.len() > 100_000 && own.len() < 50_000);
        assert!(page.contains("const part = 'page'") && own.contains("const part = 'own'"));
    }
}
