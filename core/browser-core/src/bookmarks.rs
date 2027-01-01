//! Bookmarks as a tree (docs/FORMAT.md, section 3.8).
//!
//! Every bookmark and folder is a record of its own, so that changes made on several devices can be
//! merged. After that, folders can be missing or contain each other. So the tree is put together
//! here, whatever the records say, and in the same way on every device.

use crate::store::{BOOKMARK, Change, Store};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Distance between neighbours. Leaves room to put others between them.
pub(crate) const STEP: i64 = 1 << 20;
/// Integers up to here survive in every implementation of JSON.
const MAX_ORDER: i64 = (1 << 53) - 1;
/// Deeper folders in imported files are not separated from the one they are in.
pub(crate) const MAX_DEPTH: usize = 50;
/// Longer addresses are not worth being kept on every device.
pub(crate) const MAX_URL: usize = 1 << 16;
pub(crate) const MAX_TITLE: usize = 1000;

/// A bookmark or, without URL, a folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub url: Option<String>,
    /// `None` at the top level.
    pub parent: Option<String>,
    pub depth: usize,
    /// Seconds since 1970, if known.
    #[serde(skip)]
    pub added: Option<i64>,
}

pub(crate) struct Node<'a> {
    pub value: &'a Map<String, Value>,
    pub parent: Option<&'a str>,
}

impl Node<'_> {
    pub fn text(&self, name: &str) -> &str {
        self.value.get(name).and_then(Value::as_str).unwrap_or("")
    }

    pub fn is_folder(&self) -> bool {
        self.value.get("url").is_none_or(Value::is_null)
    }

    fn order(&self) -> i64 {
        let order = self.value.get("order").and_then(Value::as_f64).unwrap_or(0.0);
        (order as i64).clamp(-MAX_ORDER, MAX_ORDER)
    }
}

pub(crate) struct Tree<'a> {
    pub nodes: BTreeMap<&'a str, Node<'a>>,
    /// In order, by folder. The top level is "".
    children: BTreeMap<&'a str, Vec<&'a str>>,
}

impl<'a> Tree<'a> {
    pub fn new(store: &'a Store) -> Self {
        let mut nodes: BTreeMap<&str, Node> = store
            .records()
            .list(BOOKMARK)
            .filter(|(id, _)| !id.is_empty())
            .filter_map(|(id, value)| Some((id, value.as_object()?)))
            .map(|(id, value)| (id, Node { value, parent: value.get("parent").and_then(Value::as_str) }))
            .collect();

        // What is in a folder that does not exist, or not yet, is at the top level.
        let folders: BTreeSet<&str> = nodes.iter().filter(|(_, n)| n.is_folder()).map(|(id, _)| *id).collect();
        for node in nodes.values_mut() {
            node.parent = node.parent.filter(|p| folders.contains(p));
        }
        // Of folders that contain each other, the one with the smallest ID is at the top level.
        let mut fine: BTreeSet<&str> = BTreeSet::new();
        for folder in folders {
            let mut path = Vec::new();
            let mut at = Some(folder);
            while let Some(id) = at.filter(|id| !fine.contains(id)) {
                if let Some(start) = path.iter().position(|p| *p == id) {
                    let first = path[start..].iter().min().expect("the path contains the folder");
                    nodes.get_mut(first).expect("it is a folder").parent = None;
                    break;
                }
                path.push(id);
                at = nodes[id].parent;
            }
            fine.extend(path);
        }

        let mut children: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (id, node) in &nodes {
            children.entry(node.parent.unwrap_or("")).or_default().push(id);
        }
        for list in children.values_mut() {
            // The sort is stable, and they are sorted by ID already.
            list.sort_by_key(|id| nodes[id].order());
        }
        Self { nodes, children }
    }

    pub fn children(&self, parent: Option<&str>) -> &[&'a str] {
        self.children.get(parent.unwrap_or("")).map_or(&[], Vec::as_slice)
    }

    /// A folder with everything in it, or a bookmark, each with its depth.
    pub fn walk(&self, start: &[&'a str]) -> Vec<(&'a str, usize)> {
        let mut found = Vec::new();
        let mut open: Vec<(&str, usize)> = start.iter().rev().map(|id| (*id, 0)).collect();
        while let Some((id, depth)) = open.pop() {
            found.push((id, depth));
            open.extend(self.children(Some(id)).iter().rev().map(|c| (*c, depth + 1)));
        }
        found
    }

    fn known(&self, id: &str) -> Result<(&'a str, &Node<'a>), String> {
        self.nodes.get_key_value(id).map(|(id, n)| (*id, n)).ok_or_else(|| "this bookmark does not exist any more".into())
    }

    fn folder(&self, id: Option<&str>) -> Result<Option<&'a str>, String> {
        let Some(id) = id else { return Ok(None) };
        let (id, node) = self.known(id)?;
        if node.is_folder() { Ok(Some(id)) } else { Err("this is not a folder".into()) }
    }

    /// Changes that put entries at a place of a folder: before `before`, or at the end.
    pub fn place(&self, entries: Vec<(String, Map<String, Value>)>, parent: Option<&str>, before: Option<&str>) -> Vec<Change> {
        let moved: BTreeSet<&str> = entries.iter().map(|(id, _)| id.as_str()).collect();
        let others: Vec<&str> = self.children(parent).iter().copied().filter(|id| !moved.contains(id)).collect();
        let at = before.and_then(|b| others.iter().position(|id| *id == b)).unwrap_or(others.len());
        let order = |i: usize| others.get(i).map(|id| self.nodes[id].order());
        let mut changes = Vec::new();
        let orders = between(at.checked_sub(1).and_then(order), order(at), entries.len()).unwrap_or_else(|| {
            // No room left there. This happens rarely enough.
            for (i, id) in others.iter().enumerate() {
                let position = if i < at { i } else { i + entries.len() };
                changes.extend(self.reordered(id, position as i64 * STEP));
            }
            (at..at + entries.len()).map(|i| i as i64 * STEP).collect()
        });
        for ((id, mut value), order) in entries.into_iter().zip(orders) {
            match parent {
                Some(p) => value.insert("parent".into(), p.into()),
                None => value.remove("parent"),
            };
            value.insert("order".into(), order.into());
            changes.push(Change::new(BOOKMARK, id, value));
        }
        changes
    }

    fn reordered(&self, id: &str, order: i64) -> Option<Change> {
        let node = &self.nodes[id];
        if node.order() == order && node.value.contains_key("order") {
            return None;
        }
        let mut value = node.value.clone();
        value.insert("order".into(), order.into());
        Some(Change::new(BOOKMARK, id, value))
    }
}

/// `n` numbers between two others, which are not included.
fn between(low: Option<i64>, high: Option<i64>, n: usize) -> Option<Vec<i64>> {
    let n = n as i64;
    let (first, step) = match (low, high) {
        (None, None) => (0, STEP),
        (Some(low), None) => (low + STEP, STEP),
        (None, Some(high)) => (high - n * STEP, STEP),
        (Some(low), Some(high)) => {
            let step = ((high - low) / (n + 1)).min(STEP);
            (low + step, step)
        }
    };
    let fits = step > 0 && first >= -MAX_ORDER && first + n * step <= MAX_ORDER;
    fits.then(|| (0..n).map(|i| first + i * step).collect())
}

pub(crate) fn new_id() -> String {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes).expect("the system provides random numbers");
    format!("{:016x}", u64::from_be_bytes(bytes))
}

/// All bookmarks and folders in the order in which they are shown. Folders come before their
/// content.
pub fn list(store: &Store) -> Vec<Item> {
    let tree = Tree::new(store);
    let item = |(id, depth): (&str, usize)| {
        let node = &tree.nodes[id];
        Item {
            id: id.into(),
            title: node.text("title").into(),
            url: (!node.is_folder()).then(|| node.text("url").into()),
            parent: node.parent.map(Into::into),
            depth,
            added: node.value.get("added").and_then(Value::as_i64),
        }
    };
    tree.walk(tree.children(None)).into_iter().map(item).collect()
}

/// What the user can do. Folders are given by ID, `None` is the top level. `before` is the ID of
/// the entry in front of which something is put; without it, at the end.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Edit {
    /// A folder has no URL.
    Add { title: String, url: Option<String>, parent: Option<String>, before: Option<String> },
    Change { id: String, title: Option<String>, url: Option<String> },
    Move { ids: Vec<String>, parent: Option<String>, before: Option<String> },
    /// With everything in them.
    Delete { ids: Vec<String> },
    /// Folders first, each by title.
    Sort { parent: Option<String> },
}

/// Changes that do this, and the ID of what was added.
pub fn edit(store: &Store, edit: &Edit, now_ms: u64) -> Result<(Vec<Change>, Option<String>), String> {
    let tree = Tree::new(store);
    let changes = match edit {
        Edit::Add { title, url, parent, before } => {
            let parent = tree.folder(parent.as_deref())?;
            let mut value = Map::new();
            value.insert("title".into(), title.trim().into());
            if let Some(url) = url {
                value.insert("url".into(), checked(url)?.into());
            }
            value.insert("added".into(), (now_ms / 1000).into());
            let id = new_id();
            return Ok((tree.place(vec![(id.clone(), value)], parent, before.as_deref()), Some(id)));
        }
        Edit::Change { id, title, url } => {
            let (id, node) = tree.known(id)?;
            // Including what this version does not know.
            let mut value = node.value.clone();
            if let Some(title) = title {
                value.insert("title".into(), title.trim().into());
            }
            if let Some(url) = url.as_ref().filter(|_| !node.is_folder()) {
                value.insert("url".into(), checked(url)?.into());
            }
            if value == *node.value { Vec::new() } else { vec![Change::new(BOOKMARK, id, value)] }
        }
        Edit::Move { ids, parent, before } => {
            let parent = tree.folder(parent.as_deref())?;
            let mut above = parent;
            while let Some(id) = above {
                if ids.iter().any(|i| i == id) {
                    return Err("a folder cannot be moved into itself".into());
                }
                above = tree.nodes[id].parent;
            }
            let entries = ids.iter().map(|id| tree.known(id).map(|(id, n)| (id.into(), n.value.clone())));
            tree.place(entries.collect::<Result<_, _>>()?, parent, before.as_deref())
        }
        Edit::Delete { ids } => {
            let known: Vec<&str> = ids.iter().filter_map(|id| Some(tree.known(id).ok()?.0)).collect();
            let all: BTreeSet<&str> = tree.walk(&known).into_iter().map(|(id, _)| id).collect();
            all.into_iter().map(|id| Change::new(BOOKMARK, id, Value::Null)).collect()
        }
        Edit::Sort { parent } => {
            let mut sorted = tree.children(tree.folder(parent.as_deref())?).to_vec();
            sorted.sort_by_cached_key(|id| {
                let node = &tree.nodes[id];
                let name = if node.text("title").is_empty() { node.text("url") } else { node.text("title") };
                (!node.is_folder(), name.to_lowercase())
            });
            sorted.iter().enumerate().filter_map(|(i, id)| tree.reordered(id, i as i64 * STEP)).collect()
        }
    };
    Ok((changes, None))
}

fn checked(url: &str) -> Result<&str, String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("there is no address".into());
    }
    if url.len() > MAX_URL { Err("this address is too long".into()) } else { Ok(url) }
}

// ---- Files of other browsers ----

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Imported {
    pub added: usize,
    /// Bookmarks that were already in the same folder, or cannot be used.
    pub skipped: usize,
}

struct Parsed {
    /// Index of the folder.
    parent: Option<usize>,
    title: String,
    url: Option<String>,
    added: Option<i64>,
}

/// Changes that add the bookmarks of a file as exported by all known browsers ("Netscape Bookmark
/// File Format"). Folders with the same name are joined.
pub fn import(store: &Store, html: &str) -> Result<(Vec<Change>, Imported), String> {
    let parsed = parse(html);
    if parsed.is_empty() {
        return Err("there are no bookmarks in this file".into());
    }
    let tree = Tree::new(store);
    let mut result = Imported::default();
    let mut changes = Vec::new();

    // IDs by folder and name or address, and the last position in every folder.
    let mut known: BTreeMap<(Option<String>, bool, String), String> = BTreeMap::new();
    let mut last: BTreeMap<Option<String>, i64> = BTreeMap::new();
    for (id, node) in &tree.nodes {
        let parent = node.parent.map(String::from);
        let name = node.text(if node.is_folder() { "title" } else { "url" });
        known.entry((parent.clone(), node.is_folder(), name.into())).or_insert_with(|| (*id).into());
        let last = last.entry(parent).or_insert(i64::MIN);
        *last = node.order().max(*last);
    }
    let mut ids: Vec<String> = Vec::with_capacity(parsed.len());
    for item in parsed {
        let parent = item.parent.map(|i| ids[i].clone());
        let is_folder = item.url.is_none();
        if item.url.as_ref().is_some_and(|u| checked(u).is_err() || u.starts_with("place:")) {
            result.skipped += 1;
            ids.push(String::new());
            continue;
        }
        let name = item.url.clone().unwrap_or_else(|| item.title.clone());
        let mut is_new = false;
        let id = known.entry((parent.clone(), is_folder, name)).or_insert_with(|| {
            is_new = true;
            new_id()
        });
        ids.push(id.clone());
        if !is_new {
            result.skipped += usize::from(!is_folder);
            continue;
        }
        result.added += usize::from(!is_folder);
        let order = last.entry(parent.clone()).and_modify(|o| *o = o.saturating_add(STEP).clamp(-MAX_ORDER, MAX_ORDER)).or_insert(0);
        let mut value = Map::new();
        value.insert("title".into(), item.title.into());
        value.insert("order".into(), (*order).into());
        for (name, v) in [("url", item.url.map(Value::from)), ("parent", parent.map(Value::from)), ("added", item.added.map(Value::from))] {
            if let Some(v) = v {
                value.insert(name.into(), v);
            }
        }
        changes.push(Change::new(BOOKMARK, id.clone(), value));
    }
    Ok((changes, result))
}

fn parse(html: &str) -> Vec<Parsed> {
    let mut items: Vec<Parsed> = Vec::new();
    // The folder every open list belongs to.
    let mut lists: Vec<Option<usize>> = Vec::new();
    // The last heading. A list that follows contains what is in that folder.
    let mut heading = None;
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = comment.split_once("-->").map_or("", |(_, r)| r);
            continue;
        }
        let tag = Tag::parse(rest);
        rest = tag.rest;
        let parent = lists.last().copied().flatten();
        let mut push = |url| {
            let title = decode(&rest[..rest.find('<').unwrap_or(rest.len())]);
            let title: String =
                title.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(MAX_TITLE).collect();
            items.push(Parsed { parent, title, url, added: tag.get("add_date").and_then(|d| d.parse().ok()).filter(|d| *d > 0) });
            items.len() - 1
        };
        match tag.name.as_str() {
            "h3" => heading = Some(push(None)),
            "a" => {
                push(Some(tag.get("href").map(|h| h.trim().to_string()).unwrap_or_default()));
                heading = None;
            }
            "dl" => lists.push(if lists.len() < MAX_DEPTH { heading.take().or(parent) } else { parent }),
            "/dl" => {
                lists.pop();
                heading = None;
            }
            _ => {}
        }
    }
    items
}

struct Tag<'a> {
    name: String,
    attributes: Vec<(String, String)>,
    /// What follows it.
    rest: &'a str,
}

impl<'a> Tag<'a> {
    /// `text` begins after the `<`.
    fn parse(text: &'a str) -> Self {
        let is_end = |c: char| c.is_ascii_whitespace() || c == '>';
        let end = text.find(is_end).unwrap_or(text.len());
        let mut tag = Self { name: text[..end].to_ascii_lowercase(), attributes: Vec::new(), rest: "" };
        let mut rest = text[end..].trim_ascii_start();
        while !rest.is_empty() {
            if let Some(after) = rest.strip_prefix('>') {
                tag.rest = after;
                break;
            }
            let end = rest.find(|c| is_end(c) || c == '=').unwrap_or(rest.len());
            let name = rest[..end].to_ascii_lowercase();
            rest = rest[end..].trim_ascii_start();
            let mut value = "";
            if let Some(after) = rest.strip_prefix('=') {
                let after = after.trim_ascii_start();
                let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''));
                (value, rest) = match quote {
                    Some(q) => after[1..].split_once(q).unwrap_or((&after[1..], "")),
                    None => after.split_at(after.find(is_end).unwrap_or(after.len())),
                };
                rest = rest.trim_ascii_start();
            }
            // Others can be large, for example icons.
            if matches!(name.as_str(), "href" | "add_date") {
                tag.attributes.push((name, decode(value)));
            }
        }
        tag
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let character = rest.char_indices().take(12).find(|(_, c)| *c == ';').and_then(|(end, _)| {
            let name = &rest[1..end];
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => number.parse(),
                    };
                    char::from_u32(code.ok()?)?
                }
            };
            Some((c, end + 1))
        });
        let (c, length) = character.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[length..];
    }
    out + rest
}

fn encode(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The same format, which all known browsers can import.
pub fn export(store: &Store) -> String {
    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
         <TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n",
    );
    let indent = |n: usize| "    ".repeat(n);
    let mut open = 0;
    for item in list(store) {
        while open > item.depth {
            out.push_str(&format!("{}</DL><p>\n", indent(open)));
            open -= 1;
        }
        let (space, title) = (indent(item.depth + 1), encode(&item.title));
        let added = item.added.map(|d| format!(" ADD_DATE=\"{d}\"")).unwrap_or_default();
        match item.url {
            Some(url) => out.push_str(&format!("{space}<DT><A HREF=\"{}\"{added}>{title}</A>\n", encode(&url))),
            None => {
                out.push_str(&format!("{space}<DT><H3{added}>{title}</H3>\n{space}<DL><p>\n"));
                open += 1;
            }
        }
    }
    for depth in (0..=open).rev() {
        out.push_str(&format!("{}</DL><p>\n", indent(depth)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn store(records: &[(&str, Value)]) -> Store {
        let mut s = Store::new("d1");
        let changes: Vec<Change> = records.iter().map(|(k, v)| Change::new(BOOKMARK, *k, v.clone())).collect();
        s.apply(&changes, 1).unwrap();
        s
    }

    fn act(s: &mut Store, e: Value) -> Result<String, String> {
        let (changes, id) = edit(s, &serde_json::from_value(e).unwrap(), 5000)?;
        s.apply(&changes, 5000).unwrap();
        Ok(id.unwrap_or_default())
    }

    /// Titles, indented by depth.
    fn view(s: &Store) -> Vec<String> {
        list(s).into_iter().map(|i| "-".repeat(i.depth) + &i.title + if i.url.is_none() { "/" } else { "" }).collect()
    }

    #[test]
    fn edits() {
        let mut s = Store::new("d1");
        let news = act(&mut s, json!({"op": "add", "title": " News "})).unwrap();
        let a = act(&mut s, json!({"op": "add", "title": "a", "url": "https://a.example/", "parent": news})).unwrap();
        let b = act(&mut s, json!({"op": "add", "title": "b", "url": " https://b.example/ "})).unwrap();
        let c = act(&mut s, json!({"op": "add", "title": "c", "url": "https://c.example/", "before": b})).unwrap();
        assert_eq!(view(&s), ["News/", "-a", "c", "b"]);
        assert_eq!(list(&s)[3].url.as_deref(), Some("https://b.example/"));
        assert_eq!(list(&s)[1].added, Some(5));

        act(&mut s, json!({"op": "move", "ids": [b], "parent": news, "before": a})).unwrap();
        assert_eq!(view(&s), ["News/", "-b", "-a", "c"]);
        let tech = act(&mut s, json!({"op": "add", "title": "Tech", "parent": news, "before": a})).unwrap();
        act(&mut s, json!({"op": "move", "ids": [a, c], "parent": tech})).unwrap();
        assert_eq!(view(&s), ["News/", "-b", "-Tech/", "--a", "--c"]);
        assert!(act(&mut s, json!({"op": "move", "ids": [news], "parent": tech})).is_err());
        assert!(act(&mut s, json!({"op": "move", "ids": [news], "parent": news})).is_err());
        assert!(act(&mut s, json!({"op": "move", "ids": [c], "parent": b})).is_err());
        assert!(act(&mut s, json!({"op": "add", "title": "", "url": " "})).is_err());

        act(&mut s, json!({"op": "change", "id": a, "title": "Z", "url": "https://z.example/"})).unwrap();
        act(&mut s, json!({"op": "change", "id": tech, "title": "zoo", "url": "https://z.example/"})).unwrap();
        act(&mut s, json!({"op": "sort", "parent": tech})).unwrap();
        act(&mut s, json!({"op": "sort", "parent": news})).unwrap();
        assert_eq!(view(&s), ["News/", "-zoo/", "--c", "--Z", "-b"]);
        // Nothing changes without a reason, as every change is synchronised.
        for e in [json!({"op": "sort", "parent": news}), json!({"op": "change", "id": a, "title": "Z"})] {
            assert!(edit(&s, &serde_json::from_value(e).unwrap(), 1).unwrap().0.is_empty());
        }
        act(&mut s, json!({"op": "delete", "ids": [tech, "unknown"]})).unwrap();
        assert_eq!(view(&s), ["News/", "-b"]);
        assert!(act(&mut s, json!({"op": "change", "id": tech, "title": "x"})).is_err());
    }

    #[test]
    fn keeps_what_it_does_not_know() {
        let mut s = store(&[("x", json!({"title": "x", "url": "u", "tags": ["t"], "order": 7}))]);
        act(&mut s, json!({"op": "change", "id": "x", "title": "y"})).unwrap();
        let folder = act(&mut s, json!({"op": "add", "title": "f"})).unwrap();
        act(&mut s, json!({"op": "move", "ids": ["x"], "parent": folder})).unwrap();
        assert_eq!(s.records().get(BOOKMARK, "x"), Some(&json!({"title": "y", "url": "u", "tags": ["t"], "order": 0, "parent": folder})));
    }

    #[test]
    fn there_is_always_room() {
        let mut s = Store::new("d1");
        for title in ["first", "last"] {
            act(&mut s, json!({"op": "add", "title": title, "url": "u"})).unwrap();
        }
        // Always at the same place.
        for i in 0..60 {
            let last = list(&s).last().unwrap().id.clone();
            act(&mut s, json!({"op": "add", "title": format!("{i:02}"), "url": "u", "before": last})).unwrap();
        }
        let first = list(&s)[0].id.clone();
        act(&mut s, json!({"op": "add", "title": "zero", "url": "u", "before": first})).unwrap();
        let titles = view(&s);
        assert_eq!((titles.len(), titles[0].as_str(), titles[1].as_str(), titles[62].as_str()), (63, "zero", "first", "last"));
        assert!(titles[2..62].is_sorted());
        // Also between two at the same position, which happens if two devices add one each.
        let mut s = store(&[("a", json!({"title": "a", "url": "u", "order": 3})), ("b", json!({"title": "b", "url": "u", "order": 3}))]);
        act(&mut s, json!({"op": "add", "title": "x", "url": "u", "before": "b"})).unwrap();
        assert_eq!(view(&s), ["a", "x", "b"]);
    }

    #[test]
    fn any_records_make_a_tree() {
        let f = |parent: &str| json!({"title": parent, "parent": parent});
        let s = store(&[
            // Folders that contain each other, one that contains itself, one in the circle.
            ("b", f("c")), ("c", f("d")), ("d", f("b")), ("e", f("e")), ("a", f("d")),
            ("lost", json!({"title": "lost", "url": "u", "parent": "deleted"})),
            ("in-bookmark", json!({"title": "in", "url": "u", "parent": "lost"})),
            ("odd", json!({"title": 5, "url": "u", "order": "x"})),
            ("huge", json!({"title": "huge", "url": "u", "order": 1e300})),
        ]);
        let ids = |s: &Store| list(s).iter().map(|i| "-".repeat(i.depth) + &i.id).collect::<Vec<_>>();
        assert_eq!(ids(&s), ["b", "-d", "--a", "--c", "e", "in-bookmark", "lost", "odd", "huge"]);
        assert!(Store::new("d1").apply(&[Change::new(BOOKMARK, "x", "text")], 1).is_err());
    }

    #[test]
    fn merges() {
        let mut a = store(&[("f", json!({"title": "f"})), ("g", json!({"title": "g", "order": 1})), ("x", json!({"title": "x", "url": "u", "order": 2}))]);
        let mut b = Store::load(&a.save(), "d2").unwrap();
        // One puts a bookmark into a folder that the other deletes, both move folders into each other.
        act(&mut a, json!({"op": "move", "ids": ["x"], "parent": "f"})).unwrap();
        act(&mut a, json!({"op": "add", "title": "y", "url": "u", "parent": "g"})).unwrap();
        act(&mut b, json!({"op": "delete", "ids": ["f"]})).unwrap();
        act(&mut b, json!({"op": "add", "title": "z", "url": "u", "parent": "g"})).unwrap();
        a.merge(b.records());
        b.merge(a.records());
        assert_eq!(view(&a), view(&b));
        let (x, all) = (list(&a).into_iter().find(|i| i.id == "x").unwrap(), view(&a));
        assert_eq!((x.depth, all.len()), (0, 4));
        assert!(all.contains(&"-y".to_string()) && all.contains(&"-z".to_string()));
    }

    const FILE: &str = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<!-- This is an automatically generated file. <DT><A HREF="no">no</A> -->
<META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8">
<TITLE>Bookmarks</TITLE>
<H1>Bookmarks</H1>
<DL><p>
    <DT><H3 ADD_DATE="1600000000" PERSONAL_TOOLBAR_FOLDER="true">Bookmarks bar</H3>
    <DL><p>
        <DT><A HREF="https://a.example/?x=1&amp;y=2" ADD_DATE="1600000001" ICON="data:image/png;base64,>AAA=">Caf&#233; &lt;b&gt; &quot;Q&quot; &unknown; &</A>
        <DD>A description
        <DT><H3>Empty</H3>
        <DL><p>
        </DL><p>
        <HR>
        <DT><A HREF='https://a2.example/' TAGS="x">Two
            lines</A>
    </DL><p>
    <dt><a add_date=0 href=https://b.example/>B</a>
    <DT><A HREF="place:sort=8">Recent</A>
</DL><p>
"#;

    #[test]
    fn imports_and_exports_files_of_browsers() {
        let mut s = store(&[("old", json!({"title": "Old", "url": "https://old.example/"}))]);
        let (changes, result) = import(&s, FILE).unwrap();
        assert_eq!(result, Imported { added: 3, skipped: 1 });
        s.apply(&changes, 2).unwrap();
        assert_eq!(view(&s), ["Old", "Bookmarks bar/", "-Café <b> \"Q\" &unknown; &", "-Empty/", "-Two lines", "B"]);
        let all = list(&s);
        assert_eq!((all[2].url.as_deref(), all[2].added, all[5].added), (Some("https://a.example/?x=1&y=2"), Some(1_600_000_001), None));
        // Once more changes nothing.
        let (changes, result) = import(&s, FILE).unwrap();
        assert_eq!((changes.len(), result), (0, Imported { added: 0, skipped: 4 }));

        // There and back.
        let file = export(&s);
        let mut t = Store::new("d2");
        let changes = import(&t, &file).unwrap().0;
        t.apply(&changes, 2).unwrap();
        assert_eq!(view(&t), view(&s));
        assert_eq!(list(&t).iter().map(|i| (&i.url, i.added)).collect::<Vec<_>>(), list(&s).iter().map(|i| (&i.url, i.added)).collect::<Vec<_>>());
        assert_eq!(file.matches("<DL>").count(), file.matches("</DL>").count());
    }

    #[test]
    fn survives_strange_files() {
        let s = Store::new("d1");
        for text in ["", "<", "<a", "<a href=", "<a href=\"", "</dl></dl><dl>", "<!--", "&", "just text"] {
            let _ = import(&s, text);
            let _ = decode(text);
        }
        assert!(import(&s, "just text").is_err());
        assert_eq!(decode("&#x41;&#0;&#xD800;&#99999999999;ä&ä;"), "A\0&#xD800;&#99999999999;ä&ä;");
        let deep = "<h3>f</h3><dl>".repeat(10_000) + "<a href=u>x</a>";
        let mut s = Store::new("d1");
        let changes = import(&s, &deep).unwrap().0;
        s.apply(&changes, 1).unwrap();
        assert!(list(&s).iter().all(|i| i.depth <= MAX_DEPTH));
    }
}
