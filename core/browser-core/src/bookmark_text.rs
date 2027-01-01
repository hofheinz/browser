//! Bookmarks as a text that people and simple programs can edit (docs/FORMAT.md, section 6).
//!
//! ```text
//! # A comment
//! https://example.org/ A title
//!
//! [News/Science]
//! https://science.example/ Another one
//! ```
//!
//! The text contains no IDs. So when it was edited, every line is compared with what is stored, in
//! order to find out what has really changed. Only that becomes a change for other devices.

use crate::bookmarks::{MAX_DEPTH, MAX_TITLE, MAX_URL, STEP, Tree, new_id};
use crate::store::{BOOKMARK, Change, LineError, Store};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Entry {
    pub url: String,
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folder {
    /// Names from the top down. Empty for the top level.
    pub path: Vec<String>,
    pub entries: Vec<Entry>,
}

/// All folders, each only once. The first one is the top level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outline {
    pub folders: Vec<Folder>,
}

impl Default for Outline {
    fn default() -> Self {
        Self { folders: vec![Folder::default()] }
    }
}

/// One line, without spaces at the ends or several in a row.
fn simple(text: &str, limit: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(limit).collect::<String>().trim_end().into()
}

fn name(title: &str) -> String {
    let name = simple(title, MAX_TITLE);
    if name.is_empty() { "unnamed".into() } else { name }
}

impl Entry {
    /// Spaces would end the address, so they are written as in addresses elsewhere.
    pub fn new(url: &str, title: &str) -> Self {
        let url = url.trim().chars().map(|c| if c.is_whitespace() { "%20".into() } else { c.to_string() }).collect();
        Self { url, title: simple(title, MAX_TITLE) }
    }
}

/// Reads `News/Science`. A name that contains `/` has a backslash in front of it.
pub fn parse_path(text: &str) -> Vec<String> {
    let mut names = vec![String::new()];
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '/' => names.push(String::new()),
            '\\' => names.last_mut().expect("never empty").extend(chars.next()),
            c => names.last_mut().expect("never empty").push(c),
        }
    }
    names.iter().map(|n| simple(n, MAX_TITLE)).filter(|n| !n.is_empty()).take(MAX_DEPTH).collect()
}

pub fn write_path(path: &[String]) -> String {
    path.iter().map(|n| n.replace('\\', "\\\\").replace('/', "\\/")).collect::<Vec<_>>().join("/")
}

impl fmt::Display for Outline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, folder) in self.folders.iter().enumerate() {
            if !folder.path.is_empty() {
                writeln!(f, "{}[{}]", if i > 0 { "\n" } else { "" }, write_path(&folder.path))?;
            }
            for e in &folder.entries {
                writeln!(f, "{}", format!("{} {}", e.url, e.title).trim_end())?;
            }
        }
        Ok(())
    }
}

impl Outline {
    pub fn parse(text: &str) -> Result<Self, Vec<LineError>> {
        let mut outline = Self::default();
        let mut errors = Vec::new();
        let mut at = 0;
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(path) = line.strip_prefix('[') {
                match path.strip_suffix(']') {
                    Some(path) => at = outline.folder(&parse_path(path)),
                    None => errors.push(LineError { line: i + 1, message: "a folder needs a closing ]".into() }),
                }
                continue;
            }
            let (url, title) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            let scheme = url.split_once(':').map_or("", |(s, _)| s);
            if scheme.is_empty() || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
                errors.push(LineError { line: i + 1, message: format!("\"{url}\" is not an address. A line is an address and then a title, or a folder in []") });
            } else if url.len() > MAX_URL {
                errors.push(LineError { line: i + 1, message: "this address is too long".into() });
            } else {
                outline.folders[at].entries.push(Entry::new(url, title));
            }
        }
        if errors.is_empty() { Ok(outline) } else { Err(errors) }
    }

    /// Index of a folder, which is made if it does not exist, with those it is in.
    pub fn folder(&mut self, path: &[String]) -> usize {
        for n in 1..path.len() {
            if self.find(&path[..n]).is_none() {
                self.folders.push(Folder { path: path[..n].to_vec(), entries: Vec::new() });
            }
        }
        self.find(path).unwrap_or_else(|| {
            self.folders.push(Folder { path: path.to_vec(), entries: Vec::new() });
            self.folders.len() - 1
        })
    }

    pub fn find(&self, path: &[String]) -> Option<usize> {
        self.folders.iter().position(|f| f.path == path)
    }

    pub fn from_store(store: &Store) -> Self {
        Old::new(&Tree::new(store)).outline()
    }

    /// Applies what has changed between two other versions. For when a text was edited while the
    /// bookmarks were changed in another way, too.
    pub fn merge(&mut self, before: &Self, after: &Self) {
        for folder in &before.folders {
            let wanted = after.find(&folder.path).map_or(&[][..], |i| &after.folders[i].entries);
            let Some(at) = self.find(&folder.path) else { continue };
            for entry in missing(&folder.entries, wanted) {
                if let Some(i) = self.folders[at].entries.iter().position(|e| e == entry) {
                    self.folders[at].entries.remove(i);
                }
            }
        }
        for folder in &after.folders {
            let had = before.find(&folder.path);
            let new = missing(&folder.entries, had.map_or(&[][..], |i| &before.folders[i].entries));
            if had.is_none() || !new.is_empty() {
                let at = self.folder(&folder.path);
                for entry in new {
                    if !self.folders[at].entries.contains(entry) {
                        self.folders[at].entries.push(entry.clone());
                    }
                }
            }
        }
        // Folders that were removed, unless something else is in them now.
        for folder in before.folders.iter().rev().filter(|f| after.find(&f.path).is_none()) {
            let is_used = self.folders.iter().any(|f| f.path.starts_with(&folder.path) && (f.path != folder.path || !f.entries.is_empty()));
            if !is_used {
                self.folders.retain(|f| f.path != folder.path);
            }
        }
    }

    /// Changes that make the stored bookmarks the same as these. The time 0 is not written down.
    pub fn changes(&self, store: &Store, now_ms: u64) -> Vec<Change> {
        let tree = Tree::new(store);
        let old = Old::new(&tree);
        if old.outline() == *self {
            return Vec::new();
        }
        changes(&tree, &old, self, now_ms)
    }
}

/// What one list has and the other one does not, in which each entry counts only once.
fn missing<'a>(list: &'a [Entry], other: &[Entry]) -> Vec<&'a Entry> {
    let mut count: HashMap<&Entry, usize> = HashMap::new();
    for e in other {
        *count.entry(e).or_default() += 1;
    }
    list.iter()
        .filter(|e| match count.get_mut(e) {
            Some(n) if *n > 0 => {
                *n -= 1;
                false
            }
            _ => true,
        })
        .collect()
}

/// What is stored, as it appears in the text.
struct Old<'a> {
    /// ID and path, in the order of the text. The top level is not among them.
    folders: Vec<(&'a str, Vec<String>)>,
    /// ID, path of the folder, and content.
    entries: Vec<(&'a str, Vec<String>, Entry)>,
}

impl<'a> Old<'a> {
    fn new(tree: &Tree<'a>) -> Self {
        let mut old = Self { folders: Vec::new(), entries: Vec::new() };
        let mut paths: HashMap<&str, Vec<String>> = HashMap::from([("", Vec::new())]);
        for (id, _) in tree.walk(tree.children(None)) {
            let node = &tree.nodes[id];
            let parent = paths[node.parent.unwrap_or("")].clone();
            if node.is_folder() {
                let path = [parent, vec![name(node.text("title"))]].concat();
                paths.insert(id, path.clone());
                old.folders.push((id, path));
            } else {
                old.entries.push((id, parent, Entry::new(node.text("url"), node.text("title"))));
            }
        }
        old
    }

    fn outline(&self) -> Outline {
        let mut outline = Outline::default();
        for (_, path) in &self.folders {
            outline.folder(path);
        }
        for (_, path, entry) in &self.entries {
            let at = outline.folder(path);
            outline.folders[at].entries.push(entry.clone());
        }
        outline
    }
}

/// For every line the ID of the bookmark that it stands for, if there is one.
fn assign<'a>(old: &Old<'a>, new: &[(&[String], &Entry)]) -> Vec<Option<&'a str>> {
    let mut found: Vec<Option<&str>> = vec![None; new.len()];
    let mut used: BTreeSet<&str> = BTreeSet::new();
    // From lines that have not changed to those where only little is still the same.
    type Key = fn(&[String], &Entry) -> (Option<Vec<String>>, Option<String>, Option<String>);
    let keys: [Key; 5] = [
        |p, e| (Some(p.into()), Some(e.url.clone()), Some(e.title.clone())),
        |p, e| (Some(p.into()), Some(e.url.clone()), None),
        |_, e| (None, Some(e.url.clone()), Some(e.title.clone())),
        |_, e| (None, Some(e.url.clone()), None),
        |p, e| (Some(p.into()), None, Some(e.title.clone()).filter(|t| !t.is_empty())),
    ];
    for (round, key) in keys.iter().enumerate() {
        let mut open: HashMap<_, VecDeque<&str>> = HashMap::new();
        for (id, path, entry) in old.entries.iter().filter(|(id, ..)| !used.contains(id)) {
            open.entry(key(path, entry)).or_default().push_back(id);
        }
        for (slot, (path, entry)) in found.iter_mut().zip(new) {
            let key = key(path, entry);
            // Titles alone only count if there are any.
            if slot.is_none() && (round < 4 || key.2.is_some()) {
                *slot = open.get_mut(&key).and_then(VecDeque::pop_front);
                used.extend(*slot);
            }
        }
    }
    found
}

fn changes(tree: &Tree, old: &Old, new: &Outline, now_ms: u64) -> Vec<Change> {
    let lines: Vec<(&[String], &Entry)> = new.folders.iter().flat_map(|f| f.entries.iter().map(|e| (f.path.as_slice(), e))).collect();
    let mut assigned = assign(old, &lines).into_iter();
    let mut wanted: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
    let added = |title: &str| {
        let mut value = Map::from_iter([("title".to_string(), Value::from(title))]);
        if now_ms > 0 {
            value.insert("added".into(), (now_ms / 1000).into());
        }
        value
    };

    let mut folders: HashMap<&[String], String> = HashMap::new();
    for (id, path) in &old.folders {
        folders.entry(path).or_insert_with(|| id.to_string());
    }
    let existing: BTreeSet<&[String]> = old.folders.iter().map(|(_, p)| p.as_slice()).collect();
    for f in new.folders.iter().filter(|f| !f.path.is_empty() && !existing.contains(f.path.as_slice())) {
        folders.insert(&f.path, new_id());
    }

    for folder in &new.folders {
        let parent = folders.get(folder.path.as_slice()).cloned();
        // What belongs into this folder, in this order.
        let mut inside: Vec<(String, Map<String, Value>)> = Vec::new();
        for entry in &folder.entries {
            let Some(id) = assigned.next().flatten() else {
                let mut value = added(&entry.title);
                value.insert("url".into(), entry.url.as_str().into());
                inside.push((new_id(), value));
                continue;
            };
            let mut value = tree.nodes[id].value.clone();
            let (_, _, before) = old.entries.iter().find(|(i, ..)| *i == id).expect("it was found there");
            // Otherwise, simplifying alone would count as a change.
            if before.title != entry.title {
                value.insert("title".into(), entry.title.as_str().into());
            }
            if before.url != entry.url {
                value.insert("url".into(), entry.url.as_str().into());
            }
            inside.push((id.into(), value));
        }
        let is_child = |f: &&Folder| f.path.len() == folder.path.len() + 1 && f.path.starts_with(&folder.path);
        let children = new.folders.iter().filter(is_child).map(|f| {
            let id = folders[f.path.as_slice()].clone();
            let value = tree.nodes.get(id.as_str()).map_or_else(|| added(f.path.last().expect("not the top level")), |n| n.value.clone());
            (id, value)
        });
        arrange(tree, old, &folder.path, parent.as_deref(), inside, children.collect(), &mut wanted);
    }

    let mut changes: Vec<Change> = Vec::new();
    let paths: BTreeSet<&[String]> = new.folders.iter().map(|f| f.path.as_slice()).collect();
    for (id, _) in old.folders.iter().filter(|(_, p)| !paths.contains(p.as_slice())) {
        changes.push(Change::new(BOOKMARK, *id, Value::Null));
    }
    let kept: BTreeSet<&str> = wanted.keys().map(String::as_str).collect();
    for (id, ..) in old.entries.iter().filter(|(id, ..)| !kept.contains(id)) {
        changes.push(Change::new(BOOKMARK, *id, Value::Null));
    }
    let is_new = |id: &str, value: &Map<String, Value>| tree.nodes.get(id).is_none_or(|n| n.value != value);
    changes.extend(wanted.iter().filter(|(id, v)| is_new(id, v)).map(|(id, v)| Change::new(BOOKMARK, id.as_str(), v.clone())));
    changes
}

type Values = Vec<(String, Map<String, Value>)>;

/// Puts bookmarks and folders into a folder, and changes as little as possible for that.
fn arrange(
    tree: &Tree,
    old: &Old,
    path: &[String],
    parent: Option<&str>,
    inside: Values,
    folders: Values,
    wanted: &mut BTreeMap<String, Map<String, Value>>,
) {
    // Several folders can have the same path. What is in any of them is in the right place.
    let here: BTreeSet<&str> = old.entries.iter().filter(|(_, p, _)| p == path).map(|(id, ..)| *id).collect();
    if let Some(all) = insert(tree, &here, parent, [&inside, &folders]) {
        wanted.extend(all);
        return;
    }
    // Another order, or no room: folders stay between the bookmarks where they were.
    let (mut inside, mut folders) = (VecDeque::from(inside), VecDeque::from(folders));
    let mut all = Vec::new();
    for id in tree.children(parent) {
        all.extend(if tree.nodes[id].is_folder() { folders.pop_front() } else { inside.pop_front() });
    }
    all.extend(inside);
    all.extend(folders);
    for (i, (id, mut value)) in all.into_iter().enumerate() {
        match parent {
            Some(p) => value.insert("parent".into(), p.into()),
            None => value.remove("parent"),
        };
        value.insert("order".into(), (i as i64 * STEP).into());
        wanted.insert(id, value);
    }
}

/// Puts what is new between what is there, if that is enough.
fn insert(tree: &Tree, here: &BTreeSet<&str>, parent: Option<&str>, lists: [&Values; 2]) -> Option<Values> {
    let siblings = tree.children(parent);
    let place_of = |id: &str| siblings.iter().position(|s| *s == id);
    let mut result = Values::new();
    let mut groups: Vec<(Values, Option<&str>)> = Vec::new();
    for list in lists {
        if !list.iter().filter_map(|(id, _)| place_of(id)).is_sorted() {
            return None;
        }
        let mut group = Values::new();
        for (id, value) in list {
            let at = place_of(id);
            if at.is_none() && !here.contains(id.as_str()) {
                group.push((id.clone(), value.clone()));
                continue;
            }
            if let Some(at) = at
                && !group.is_empty()
            {
                groups.push((std::mem::take(&mut group), Some(siblings[at])));
            }
            result.push((id.clone(), value.clone()));
        }
        // What comes at the end of both lists has to get different places.
        match groups.iter_mut().find(|(_, next)| next.is_none()) {
            Some((end, _)) => end.extend(group),
            None => groups.push((group, None)),
        }
    }
    for (group, next) in groups {
        let n = group.len();
        let changes = tree.place(group, parent, next);
        if changes.len() != n {
            return None;
        }
        result.extend(changes.into_iter().filter_map(|c| Some((c.key, c.value.as_object()?.clone()))));
    }
    Some(result)
}

/// Puts the comments of an older version of a text in front of the same lines of a new one. If a
/// line does not exist any more, its comments belong to the next one.
pub fn keep_comments(old: &str, new: &str) -> String {
    let address = |line: &str| line.split_whitespace().next().filter(|a| !a.starts_with('[')).map(str::to_string);
    let lines: BTreeSet<&str> = new.lines().map(str::trim).collect();
    let addresses: BTreeSet<String> = new.lines().filter_map(address).collect();
    let mut comments: HashMap<String, Vec<&str>> = HashMap::new();
    let mut open = Vec::new();
    let mut is_start = true;
    let mut result = String::new();
    for line in old.lines() {
        let line = line.trim_end();
        let key = line.trim();
        if key.starts_with('#') {
            open.push(line);
        } else if key.is_empty() {
            if is_start && !open.is_empty() {
                // What is separated from everything else at the beginning is about the whole file.
                result += &open.drain(..).map(|l| format!("{l}\n")).collect::<String>();
                result.push('\n');
            }
        } else {
            is_start = false;
            let key = if lines.contains(key) { Some(key.to_string()) } else { address(key).filter(|a| addresses.contains(a)) };
            if let Some(key) = key {
                comments.entry(key).or_default().append(&mut open);
            }
        }
    }
    for line in new.lines() {
        let mut above = comments.remove(line.trim()).unwrap_or_default();
        above.extend(address(line).and_then(|a| comments.remove(&a)).into_iter().flatten());
        for comment in above {
            result += &format!("{comment}\n");
        }
        result += &format!("{line}\n");
    }
    for comment in open {
        result += &format!("{comment}\n");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bookmarks::{self, Edit};

    /// IDs in the order of the text, so that it is visible what was kept.
    fn ids(store: &Store) -> Vec<String> {
        bookmarks::list(store).into_iter().map(|i| format!("{}={}", i.id, i.url.unwrap_or(i.title))).collect()
    }

    fn store(text: &str) -> Store {
        let mut store = Store::new("00000000000000aa");
        edit(&mut store, text);
        store
    }

    /// Applies a text, and returns how many records this has changed.
    fn edit(store: &mut Store, text: &str) -> usize {
        let changes = Outline::parse(text).unwrap().changes(store, 5000);
        store.apply(&changes, 5000).unwrap();
        assert_eq!(Outline::from_store(store).to_string(), Outline::parse(text).unwrap().to_string());
        changes.len()
    }

    const TEXT: &str = "https://a.example/ A\nhttps://b.example/ B\nhttps://c.example/ C\n\n[News]\nhttps://n.example/ N\n\n[News/Science]\nhttps://s.example/ S\nhttps://t.example/\n\n[Empty]\n";

    #[test]
    fn a_text_survives() {
        let s = store(TEXT);
        assert_eq!(Outline::from_store(&s).to_string(), TEXT);
        assert!(Outline::parse(TEXT).unwrap().changes(&s, 9).is_empty());
        // Everything that is only written differently.
        let messy = TEXT.replace("[News/Science]", "# c\n  [ News /Science]").replace(" A\n", "   A  \n\n");
        assert!(Outline::parse(&messy).unwrap().changes(&s, 9).is_empty());
    }

    #[test]
    fn only_what_was_edited_changes() {
        let mut s = store(TEXT);
        let before = ids(&s);
        assert_eq!(edit(&mut s, &TEXT.replace(" B\n", " New title\n")), 1);
        assert_eq!(ids(&s), before);
        assert_eq!(edit(&mut s, TEXT), 1);
        // Another address with the same title is still the same bookmark.
        assert_eq!(edit(&mut s, &TEXT.replace("https://n.example/ N", "https://new.example/ N")), 1);
        assert_eq!(edit(&mut s, TEXT), 1);
        assert_eq!(ids(&s), before);
        // Added in the middle, removed, moved to a folder.
        assert_eq!(edit(&mut s, &TEXT.replace("https://b.example/ B\n", "https://b.example/ B\nhttps://x.example/ X\n")), 1);
        assert_eq!(edit(&mut s, TEXT), 1);
        assert_eq!(edit(&mut s, &TEXT.replace("https://b.example/ B\n", "").replace("[News]\n", "[News]\nhttps://b.example/ B\n")), 1);
        let id = |s: &Store, url: &str| ids(s).iter().find(|i| i.ends_with(url)).unwrap().clone();
        assert!(before.contains(&id(&s, "https://b.example/")));
        assert_eq!(edit(&mut s, TEXT), 1);
        assert_eq!(ids(&s), before);
    }

    #[test]
    fn order() {
        let mut s = store(TEXT);
        edit(&mut s, &TEXT.replace("https://a.example/ A\nhttps://b.example/ B\n", "https://b.example/ B\nhttps://a.example/ A\n"));
        edit(&mut s, "https://a.example/ A\n\n[Empty]\n\n[News]\n\n[News/Science]\n");
        // Folders can be between bookmarks, which the text does not show. Nothing moves because of it.
        let mut s = Store::new("00000000000000aa");
        for (title, url) in [("F", None), ("A", Some("https://a.example/")), ("G", None), ("B", Some("https://b.example/"))] {
            let (c, _) = bookmarks::edit(&s, &Edit::Add { title: title.into(), url: url.map(Into::into), parent: None, before: None }, 1).unwrap();
            s.apply(&c, 1).unwrap();
        }
        let names = |s: &Store| bookmarks::list(s).into_iter().map(|i| i.title).collect::<String>();
        assert_eq!(edit(&mut s, "https://a.example/ A\nhttps://b.example/ B\nhttps://c.example/ C\n\n[F]\n\n[G]\n"), 1);
        assert_eq!(names(&s), "FAGBC");
        edit(&mut s, "https://b.example/ B\nhttps://a.example/ A\nhttps://c.example/ C\n\n[F]\n\n[G]\n");
        assert_eq!(names(&s), "FBGAC");
        edit(&mut s, "https://b.example/ B\nhttps://a.example/ A\nhttps://c.example/ C\n\n[G]\n\n[F]\n");
        assert_eq!(names(&s), "GBFAC");
    }

    #[test]
    fn folders() {
        let mut s = store(TEXT);
        // Renaming: the bookmarks stay the same.
        let before: BTreeSet<String> = ids(&s).into_iter().filter(|i| i.contains("https")).collect();
        edit(&mut s, &TEXT.replace("News", "Press"));
        assert_eq!(ids(&s).into_iter().filter(|i| i.contains("https")).collect::<BTreeSet<_>>(), before);
        // A folder without the one it is in, and special characters.
        let outline = Outline::parse("[A\\/B/C\\\\D]\nhttps://x.example/ [not] a folder").unwrap();
        assert_eq!(outline.folders.iter().map(|f| f.path.join("|")).collect::<Vec<_>>(), ["", "A/B", "A/B|C\\D"]);
        assert_eq!(outline.to_string(), "\n[A\\/B]\n\n[A\\/B/C\\\\D]\nhttps://x.example/ [not] a folder\n");
        edit(&mut s, &outline.to_string());
        assert_eq!(edit(&mut s, ""), 3);
        // Back to the top level.
        assert_eq!(Outline::parse("[A]\nhttps://a.example/\n[/]\nhttps://b.example/").unwrap().folders[0].entries.len(), 1);
    }

    #[test]
    fn what_other_devices_have_made() {
        let mut s = Store::new("00000000000000aa");
        let values = [
            ("f1", serde_json::json!({"title": "F", "order": 1})),
            ("f2", serde_json::json!({"title": "F", "order": 2})),
            ("a", serde_json::json!({"title": "line\nbreak  and spaces ", "url": "https://a.example/ b", "parent": "f2", "x-unknown": 1})),
            ("g", serde_json::json!({"title": " ", "parent": "f1"})),
        ];
        s.apply(&values.map(|(k, v)| Change::new(BOOKMARK, k, v)), 1).unwrap();
        let text = Outline::from_store(&s).to_string();
        assert_eq!(text, "\n[F]\nhttps://a.example/%20b line break and spaces\n\n[F/unnamed]\n");
        assert!(Outline::parse(&text).unwrap().changes(&s, 1).is_empty());
        // An edit elsewhere touches none of this.
        let changes = Outline::parse(&format!("https://n.example/ N\n{text}")).unwrap().changes(&s, 1);
        assert_eq!(changes.len(), 1);
        let changes = Outline::parse(&text.replace("line", "Line")).unwrap().changes(&s, 1);
        assert_eq!(changes, [Change::new(BOOKMARK, "a", serde_json::json!({"title": "Line break and spaces", "url": "https://a.example/ b", "parent": "f2", "x-unknown": 1}))]);
    }

    #[test]
    fn any_edit_gives_what_was_written() {
        // A simple generator of numbers, so that failures can be repeated.
        let mut seed = 1u64;
        let mut random = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let mut s = Store::new("00000000000000aa");
        for round in 0..400 {
            let mut outline = Outline::default();
            for path in [&["A"][..], &["A", "B"], &["A", "C"], &["D"], &["D", "B"], &["E"]] {
                if random(4) > 0 {
                    outline.folder(&path.iter().map(|n| n.to_string()).collect::<Vec<_>>());
                }
            }
            for folder in &mut outline.folders {
                for _ in 0..random(6) {
                    folder.entries.push(Entry::new(&format!("https://{}.example/", random(7)), &format!("T{}", random(3))));
                }
            }
            // As other devices can leave it: several entries at the same place, or anywhere.
            if round % 3 == 0 {
                let mut changes = Vec::new();
                for (id, value) in s.records().list(BOOKMARK) {
                    let mut value = value.clone();
                    value["order"] = (random(4) * random(3)).into();
                    changes.push(Change::new(BOOKMARK, id, value));
                }
                s.apply(&changes, 1).unwrap();
            }
            let changes = outline.changes(&s, 5000);
            s.apply(&changes, 5000).unwrap();
            let sorted = |mut o: Outline| {
                o.folders.sort_by(|a, b| a.path.cmp(&b.path));
                o
            };
            assert_eq!(sorted(Outline::from_store(&s)), sorted(outline.clone()), "round {round}");
            assert!(outline.changes(&s, 5000).is_empty(), "round {round}");
        }
    }

    #[test]
    fn both_changed() {
        let before = Outline::parse(TEXT).unwrap();
        let after = Outline::parse(&TEXT.replace("https://a.example/ A", "https://x.example/ X").replace("\n[Empty]\n", "\n[New]\nhttps://y.example/\n")).unwrap();
        let mut now = Outline::parse(&TEXT.replace("https://b.example/ B\n", "").replace("https://s.example/ S", "https://s.example/ Other")).unwrap();
        now.merge(&before, &after);
        assert_eq!(
            now.to_string(),
            "https://c.example/ C\nhttps://x.example/ X\n\n[News]\nhttps://n.example/ N\n\n[News/Science]\nhttps://s.example/ Other\nhttps://t.example/\n\n[New]\nhttps://y.example/\n"
        );
        let mut same = before.clone();
        same.merge(&before, &before);
        assert_eq!(same, before);
    }

    #[test]
    fn mistakes() {
        let errors = Outline::parse("https://a.example/ A\nno address\n[open\nwww.example.org x").unwrap_err();
        assert_eq!(errors.iter().map(|e| e.line).collect::<Vec<_>>(), [2, 3, 4]);
    }

    #[test]
    fn comments_stay_where_they_were() {
        let old = "# About this file\n\n# my favourite\nhttps://a.example/ A\n\n[F]\n# in F\nhttps://b.example/ B\n# the end\n";
        let new = "https://x.example/ X\nhttps://a.example/ A\n\n[F]\nhttps://b.example/ B\n";
        assert_eq!(
            keep_comments(old, new),
            "# About this file\n\nhttps://x.example/ X\n# my favourite\nhttps://a.example/ A\n\n[F]\n# in F\nhttps://b.example/ B\n# the end\n"
        );
        assert_eq!(keep_comments("", new), new);
        // Changed titles, and lines that are gone.
        let new = "https://b.example/ Other\n";
        assert_eq!(keep_comments(old, new), "# About this file\n\n# my favourite\n# in F\nhttps://b.example/ Other\n# the end\n");
    }
}
