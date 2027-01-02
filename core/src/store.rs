//! The client's state: all records, the clock, and the rule tables derived from them.

use crate::host;
use crate::records::{Entry, FormatError, Records, Stamp, Unstamped, order};
use crate::rules::{Action, Match, RequestType, Rule, RuleSet, RuleType};
use crate::sharing::{self, Share, Sharing};
use crate::sync::LOCAL_PREFIX;
use crate::switches::{self, Switch, SwitchSet, Value as SwitchValue};
use crate::trusted::{Directive, TrustedSites};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const RULE: &str = "rule";
pub const URL_RULE: &str = "url-rule";
pub const SWITCH: &str = "switch";
pub const TRUSTED: &str = "trusted";
pub const LIST: &str = "list";
pub const USER_FILTER: &str = "userfilter";
pub const BOOKMARK: &str = "bookmark";

/// Collections whose keys give an order (see `records::order`).
const ORDERED: [&str; 1] = [USER_FILTER];

/// One edit. A `null` value deletes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    #[serde(rename = "c")]
    pub collection: String,
    #[serde(rename = "k")]
    pub key: String,
    #[serde(rename = "v")]
    pub value: Value,
}

impl Change {
    pub fn new(collection: &str, key: impl Into<String>, value: impl Into<Value>) -> Self {
        Self { collection: collection.into(), key: key.into(), value: value.into() }
    }

    /// Checks the key and value of collections this version understands, and normalises the key.
    /// Everything else passes unchanged.
    fn validated(&self) -> Result<Self, String> {
        let mut result = self.clone();
        let text = match (&self.value, self.collection.as_str()) {
            (Value::Null, _) => return Ok(result),
            (Value::String(s), RULE | URL_RULE | SWITCH) => format!("{} {s}", self.key),
            (_, RULE | URL_RULE | SWITCH) => return Err("the value must be a string".into()),
            _ => self.key.clone(),
        };
        match self.collection.as_str() {
            RULE | URL_RULE => {
                let rule = Rule::parse(&text)?;
                if (self.collection == RULE) != matches!(rule, Rule::Host { .. }) {
                    return Err("host rule and URL rule mixed up".into());
                }
                result.key = rule.key();
            }
            SWITCH => result.key = Switch::parse(&text)?.key(),
            TRUSTED => {
                result.key = Directive::parse(&text)?.text;
                if self.value != json!(true) {
                    return Err("the value must be true".into());
                }
            }
            USER_FILTER if !self.value.is_string() => return Err("the value must be a string".into()),
            BOOKMARK if !self.value.is_object() => return Err("the value must be an object".into()),
            _ => {}
        }
        Ok(result)
    }
}

/// Converts a line of the rule text to a change.
fn parse_line(line: &str) -> Result<Change, String> {
    if Switch::looks_like_one(line) {
        let s = Switch::parse(line)?;
        return Ok(Change::new(SWITCH, s.key(), s.value));
    }
    let rule = Rule::parse(line)?;
    let collection = if matches!(rule, Rule::Host { .. }) { RULE } else { URL_RULE };
    Ok(Change::new(collection, rule.key(), rule.action().as_str()))
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct LineError {
    /// Counted from 1.
    pub line: usize,
    pub message: String,
}

/// Result of an import, per collection.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct ImportSummary {
    /// Records added or changed.
    pub changed: BTreeMap<String, usize>,
    /// Records of the store removed because the import replaces its collection.
    pub removed: BTreeMap<String, usize>,
    /// Records that were already there.
    pub unchanged: usize,
    pub errors: Vec<String>,
}

#[derive(Default)]
struct Tables {
    rules: RuleSet,
    switches: SwitchSet,
    trusted: TrustedSites,
}

/// Result of [`Store::decide`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// The page is trusted (the directive), nothing is filtered.
    Trusted(String),
    /// A rule or switch blocks or allows the request.
    Rule(Match),
    /// The filter lists decide. Holds the `noop` rule, if one applied.
    Lists(Option<Match>),
}

pub struct Store {
    records: Records,
    /// Changes that are valid until the browser is closed. Never written or synchronised.
    temporary: BTreeMap<(String, String), Value>,
    device: String,
    clock: Stamp,
    tables: Tables,
}

impl Store {
    pub fn new(device: &str) -> Self {
        Self {
            records: Records::default(),
            temporary: BTreeMap::new(),
            device: device.into(),
            clock: Stamp::default(),
            tables: Tables::default(),
        }
    }

    pub fn load(snapshot: &str, device: &str) -> Result<Self, FormatError> {
        let (records, _) = Records::from_snapshot(snapshot)?;
        let mut store = Self::new(device);
        store.clock = records.latest_stamp();
        store.records = records;
        store.rebuild();
        Ok(store)
    }

    pub fn records(&self) -> &Records {
        &self.records
    }

    /// The time of the latest change, no matter where it was made.
    pub fn clock(&self) -> Stamp {
        self.clock
    }

    /// Whether something that other devices should get was changed after a certain time.
    pub fn has_shared_since(&self, since: Stamp) -> bool {
        Sharing::of(&self.records).has_shared_since(&self.records, since)
    }

    pub fn save(&self) -> String {
        self.records.to_snapshot()
    }

    /// Current value including temporary changes.
    pub fn get(&self, collection: &str, key: &str) -> Option<&Value> {
        match self.temporary.get(&(collection.to_string(), key.to_string())) {
            Some(v) => Some(v).filter(|v| !v.is_null()),
            None => self.records.get(collection, key),
        }
    }

    fn effective(&self, collection: &str) -> BTreeMap<&str, &Value> {
        let mut all: BTreeMap<&str, &Value> = self.records.list(collection).collect();
        for ((c, k), v) in &self.temporary {
            if c == collection {
                if v.is_null() { all.remove(k.as_str()) } else { all.insert(k, v) };
            }
        }
        all
    }

    fn rebuild(&mut self) {
        let mut t = Tables::default();
        // Records this version cannot use are skipped here, but stay in the store.
        for collection in [RULE, URL_RULE] {
            for (k, v) in self.effective(collection) {
                if let Some(Ok(rule)) = v.as_str().map(|v| Rule::parse(&format!("{k} {v}"))) {
                    t.rules.insert(&rule);
                }
            }
        }
        for (k, v) in self.effective(SWITCH) {
            if let Some(Ok(switch)) = v.as_str().map(|v| Switch::parse(&format!("{k} {v}"))) {
                t.switches.insert(&switch);
            }
        }
        for k in self.effective(TRUSTED).into_keys() {
            t.trusted.0.extend(Directive::parse(k));
        }
        self.tables = t;
    }

    /// Applies edits by the user: all of them, or none if one is invalid.
    pub fn apply(&mut self, changes: &[Change], now_ms: u64) -> Result<(), String> {
        let valid = changes
            .iter()
            .map(|c| c.validated().map_err(|e| format!("{} {}: {e}", c.collection, c.key)))
            .collect::<Result<Vec<_>, _>>()?;
        for c in valid {
            self.temporary.remove(&(c.collection.clone(), c.key.clone()));
            self.write(&c, now_ms);
        }
        self.rebuild();
        Ok(())
    }

    /// Like [`Self::apply`], but only until [`Self::clear_temporary`] or the end of the process.
    pub fn apply_temporarily(&mut self, changes: &[Change]) -> Result<(), String> {
        let valid = changes
            .iter()
            .map(|c| c.validated().map_err(|e| format!("{} {}: {e}", c.collection, c.key)))
            .collect::<Result<Vec<_>, _>>()?;
        for c in valid {
            let place = (c.collection, c.key);
            if self.records.get(&place.0, &place.1).unwrap_or(&Value::Null) == &c.value {
                self.temporary.remove(&place);
            } else {
                self.temporary.insert(place, c.value);
            }
        }
        self.rebuild();
        Ok(())
    }

    pub fn temporary(&self) -> Vec<Change> {
        self.temporary.iter().map(|((c, k), v)| Change::new(c, k, v.clone())).collect()
    }

    pub fn clear_temporary(&mut self) {
        self.temporary.clear();
        self.rebuild();
    }

    /// Makes all temporary changes permanent.
    pub fn keep_temporary(&mut self, now_ms: u64) {
        for change in self.temporary() {
            self.write(&change, now_ms);
        }
        self.clear_temporary();
    }

    /// Writes a record unless it already has this value.
    fn write(&mut self, c: &Change, now_ms: u64) -> bool {
        let old = self.records.entry(&c.collection, &c.key);
        if old.map_or(&Value::Null, |e| &e.value) == &c.value {
            return false;
        }
        self.clock = self.clock.next(now_ms);
        let entry = Entry {
            value: c.value.clone(),
            stamp: self.clock,
            device: self.device.clone(),
            extra: Map::new(),
        };
        self.records.insert(&c.collection, &c.key, entry)
    }

    /// Merges records of other devices. Returns the collections that changed.
    pub fn merge(&mut self, other: &Records) -> Vec<String> {
        let changed = self.records.merge(other);
        self.clock = self.clock.max(self.records.latest_stamp());
        if !changed.is_empty() {
            self.rebuild();
        }
        changed
    }

    /// Changes with which devices a group of records is shared. `uploaded_ms` is the time of the last
    /// upload. Returns what changed.
    pub fn share(&mut self, sharing: &Sharing, group: &str, share: Share, now_ms: u64, uploaded_ms: u64) -> Vec<String> {
        let old = Sharing::of(&self.records);
        // If nothing was uploaded since the last choice, it has not had an effect yet.
        let chosen = self.records.entry(sharing::CHOICES, group).map_or(0, |e| e.stamp.ms);
        let uploaded_ms = if chosen > uploaded_ms { 0 } else { uploaded_ms };
        self.write(&Change::new(sharing::CHOICES, group, serde_json::to_value(share).unwrap_or_default()), now_ms);
        let changed = sharing.replace(&old, &mut self.records, uploaded_ms);
        self.rebuild();
        changed
    }

    /// Forgets what this device only keeps for others.
    pub fn forget_others(&mut self) {
        self.records.retain(|c, _| !sharing::is_aside(c));
    }

    /// For the user. What only concerns this device, and what it keeps for others, is left out.
    pub fn export(&self) -> String {
        self.records.to_snapshot_filtered(|c| !c.starts_with(LOCAL_PREFIX))
    }

    pub fn expire_tombstones(&mut self, now_ms: u64) {
        self.records.expire_tombstones(now_ms);
    }

    // ---- Import ----

    /// Imports a file as a change made by the user now. With `replace`, the collections that occur
    /// in the file are emptied first; other collections are never touched. `dry_run` only computes
    /// the summary.
    pub fn import(&mut self, snapshot: &str, replace: bool, dry_run: bool, now_ms: u64) -> Result<ImportSummary, FormatError> {
        let (stamped, unstamped) = Records::from_snapshot(snapshot)?;
        // Time stamps of a backup are not used: restoring it is a change made now.
        let mut incoming = unstamped;
        for collection in stamped.collections() {
            incoming.extend(stamped.list(collection).map(|(k, v)| Unstamped {
                collection: collection.into(),
                key: k.into(),
                value: v.clone(),
                extra: Map::new(),
            }));
        }

        let mut summary = ImportSummary::default();
        let mut changes: Vec<Change> = Vec::new();
        let mut lists: BTreeMap<String, Vec<(String, Value)>> = BTreeMap::new();
        for r in incoming {
            if r.collection.starts_with(LOCAL_PREFIX) {
                continue;
            }
            let change = Change { collection: r.collection, key: r.key, value: r.value };
            match change.validated() {
                Ok(c) if ORDERED.contains(&c.collection.as_str()) => {
                    lists.entry(c.collection).or_default().push((c.key, c.value));
                }
                Ok(c) => changes.push(c),
                Err(e) => summary.errors.push(format!("{} {}: {e}", change.collection, change.key)),
            }
        }

        // Ordered lists: keys of the file only give the order. Skip what is already there and
        // append the rest.
        for (collection, mut items) in lists {
            items.sort_by(|a, b| a.0.cmp(&b.0));
            let mut seen: BTreeSet<String> = BTreeSet::new();
            if replace {
                for (k, _) in self.records.list(&collection) {
                    changes.push(Change::new(&collection, k, Value::Null));
                }
            } else {
                seen.extend(self.records.list(&collection).map(|(_, v)| v.to_string()));
            }
            let new: Vec<Value> = items.into_iter().map(|(_, v)| v).filter(|v| seen.insert(v.to_string()) || is_comment(v)).collect();
            let last = self.records.list(&collection).last().map(|(k, _)| k.to_string());
            // An import that adds nothing but comments is a repetition.
            if new.iter().all(is_comment) && !replace {
                summary.unchanged += new.len();
                continue;
            }
            match order::between(last.as_deref(), None, new.len(), &self.device) {
                Some(keys) => {
                    changes.extend(keys.into_iter().zip(new).map(|(k, v)| Change::new(&collection, k, v)));
                }
                None => summary.errors.push(format!("{collection}: no room left at the end of the list")),
            }
        }

        if replace {
            let mentioned: BTreeSet<(&str, &str)> =
                changes.iter().map(|c| (c.collection.as_str(), c.key.as_str())).collect();
            let collections: BTreeSet<&str> = mentioned.iter().map(|(c, _)| *c).collect();
            let gone: Vec<Change> = collections
                .into_iter()
                .flat_map(|c| self.records.list(c).map(move |(k, _)| (c, k)))
                .filter(|place| !mentioned.contains(place))
                .map(|(c, k)| Change::new(c, k, Value::Null))
                .collect();
            changes.extend(gone);
        }

        for c in &changes {
            let old = self.records.get(&c.collection, &c.key).unwrap_or(&Value::Null);
            if *old == c.value {
                summary.unchanged += 1;
                continue;
            }
            let counts = if c.value.is_null() { &mut summary.removed } else { &mut summary.changed };
            *counts.entry(c.collection.clone()).or_default() += 1;
            if !dry_run {
                self.temporary.remove(&(c.collection.clone(), c.key.clone()));
                self.write(c, now_ms);
            }
        }
        if !dry_run {
            self.rebuild();
        }
        Ok(summary)
    }

    // ---- Text editor ----

    /// All permanent rules and switches as text, sorted.
    pub fn rules_text(&self) -> String {
        let mut out = String::new();
        for collection in [SWITCH, RULE, URL_RULE] {
            for (k, v) in self.records.list(collection) {
                if let Some(v) = v.as_str() {
                    out.push_str(&format!("{k} {v}\n"));
                }
            }
        }
        out
    }

    /// Replaces all rules and switches by `text`. Changes nothing if there is an error. Comments
    /// (`#`) are allowed, but not stored.
    pub fn set_rules_text(&mut self, text: &str, now_ms: u64) -> Result<(), Vec<LineError>> {
        let mut errors = Vec::new();
        let mut wanted: BTreeMap<(String, String), Value> = BTreeMap::new();
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            // Lines that this version cannot parse, but that are already stored, stay as they are.
            match parse_line(line).or_else(|e| self.stored_line(line).ok_or(e)) {
                Ok(c) => match wanted.insert((c.collection, c.key), c.value.clone()) {
                    Some(old) if old != c.value => errors.push(LineError {
                        line: i + 1,
                        message: "contradicts an earlier line".into(),
                    }),
                    _ => {}
                },
                Err(message) => errors.push(LineError { line: i + 1, message }),
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let mut changes: Vec<Change> = Vec::new();
        for collection in [SWITCH, RULE, URL_RULE] {
            for (k, v) in self.records.list(collection) {
                if v.is_string() && !wanted.contains_key(&(collection.to_string(), k.to_string())) {
                    changes.push(Change::new(collection, k, Value::Null));
                }
            }
        }
        changes.extend(wanted.into_iter().map(|((c, k), v)| Change { collection: c, key: k, value: v }));
        for c in &changes {
            self.temporary.remove(&(c.collection.clone(), c.key.clone()));
            self.write(c, now_ms);
        }
        self.rebuild();
        Ok(())
    }

    fn stored_line(&self, line: &str) -> Option<Change> {
        let (key, value) = line.rsplit_once(' ')?;
        [SWITCH, RULE, URL_RULE]
            .into_iter()
            .find(|c| self.records.get(c, key).and_then(Value::as_str) == Some(value))
            .map(|c| Change::new(c, key, value))
    }

    // ---- User filters ----

    pub fn user_filters(&self) -> String {
        self.records
            .list(USER_FILTER)
            .filter_map(|(_, v)| v.as_str())
            .fold(String::new(), |out, line| out + line + "\n")
    }

    /// Replaces the user filters by `text`, keeping the records of unchanged lines, so that edits
    /// on two devices merge.
    pub fn set_user_filters(&mut self, text: &str, now_ms: u64) {
        let old: Vec<(String, String)> = self
            .records
            .list(USER_FILTER)
            .filter_map(|(k, v)| Some((k.to_string(), v.as_str()?.to_string())))
            .collect();
        let new: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect();
        let kept = common_subsequence(&old.iter().map(|(_, v)| v.as_str()).collect::<Vec<_>>(), &new);

        let mut changes: Vec<Change> = Vec::new();
        let kept_old: BTreeSet<usize> = kept.iter().map(|(o, _)| *o).collect();
        for (i, (k, _)) in old.iter().enumerate() {
            if !kept_old.contains(&i) {
                changes.push(Change::new(USER_FILTER, k.as_str(), Value::Null));
            }
        }
        // Fill the gaps between kept lines.
        let mut from = 0;
        let mut before: Option<&str> = None;
        let mut full = false;
        for (o, n) in kept.iter().map(|(o, n)| (Some(*o), *n)).chain([(None, new.len())]) {
            let after = o.map(|o| old[o].0.as_str());
            if n > from {
                match order::between(before, after, n - from, &self.device) {
                    Some(keys) => changes.extend(
                        keys.into_iter().zip(&new[from..n]).map(|(k, v)| Change::new(USER_FILTER, k, *v)),
                    ),
                    None => full = true,
                }
            }
            before = after;
            from = n + 1;
        }
        if full {
            // No room between two neighbours: number the whole list again.
            changes = old.iter().map(|(k, _)| Change::new(USER_FILTER, k.as_str(), Value::Null)).collect();
            let suffix = format!("{}x", self.device);
            let keys = order::between(None, None, new.len(), &suffix).unwrap_or_default();
            changes.extend(keys.into_iter().zip(&new).map(|(k, v)| Change::new(USER_FILTER, k, *v)));
        }
        for c in &changes {
            self.write(c, now_ms);
        }
    }

    // ---- Evaluation ----

    pub fn switch<'a>(&'a self, name: &str, host: &'a str) -> SwitchValue<'a> {
        self.tables.switches.get(name, host)
    }

    pub fn trusted(&self, page_url: &str) -> Option<&str> {
        self.tables.trusted.find(page_url).map(|d| d.text.as_str())
    }

    pub fn switches(&self) -> &SwitchSet {
        &self.tables.switches
    }

    pub fn rules(&self) -> &RuleSet {
        &self.tables.rules
    }

    /// Whether scripts of other sites may run on a host, apart from rules for single ones.
    pub fn allows_third_party_scripts(&self, host: &str) -> bool {
        self.tables.rules.evaluate_type(host, RuleType::ThirdPartyScript).is_none_or(|m| m.action != Action::Block)
    }

    /// What the rules say about a request, in uBO's order. `page_url` is the page shown in the tab.
    pub fn decide(&self, page_url: &str, request_url: &str, kind: RequestType) -> Decision {
        if let Some(directive) = self.trusted(page_url) {
            return Decision::Trusted(directive.into());
        }
        if kind == RequestType::Document {
            // As in uBO, only the filter lists can block whole pages.
            return Decision::Lists(None);
        }
        let page = host::of_url(page_url).unwrap_or("");
        let by_switch = match kind {
            RequestType::Font if self.tables.switches.is_on("no-remote-fonts", page) => Some("no-remote-fonts"),
            RequestType::Script if self.tables.switches.is_on("no-scripting", page) => Some("no-scripting"),
            _ => None,
        };
        if let Some(name) = by_switch {
            let from = self.switch(name, page).from.unwrap_or("*");
            return Decision::Rule(Match {
                action: Action::Block,
                rule: format!("{name}: {from} true"),
                source: from.into(),
            });
        }
        let found = self.tables.rules.evaluate_url(page, request_url, kind).or_else(|| {
            self.tables.rules.evaluate(page, host::of_url(request_url).unwrap_or(""), kind)
        });
        match found {
            Some(m) if m.action != Action::Noop => Decision::Rule(m),
            other => Decision::Lists(other),
        }
    }

    /// Everything the per-site view shows for a page.
    pub fn site_view(&self, page_url: &str) -> Value {
        let host = host::of_url(page_url).unwrap_or("");
        let mut switch_values = Map::new();
        for d in switches::DEFINITIONS {
            let v = self.switch(d.name, host);
            switch_values.insert(d.name.into(), json!({"value": v.value, "from": v.from}));
        }
        let mut types = Map::new();
        for kind in RuleType::ALL {
            let m = self.tables.rules.evaluate_type(host, kind);
            types.insert(
                kind.as_str().into(),
                m.map_or(Value::Null, |m| json!({"action": m.action, "from": m.source, "rule": m.rule})),
            );
        }
        json!({
            "host": host,
            "site": host::site(host),
            "trusted": self.trusted(page_url),
            "switches": switch_values,
            "types": types,
        })
    }

    /// Hosts that have rules, switches or a trusted-site entry of their own, with the number of
    /// entries.
    pub fn sites(&self) -> BTreeMap<String, usize> {
        let mut sites: BTreeMap<String, usize> = BTreeMap::new();
        let mut add = |host: &str| {
            if host != "*" {
                *sites.entry(host.into()).or_default() += 1;
            }
        };
        for collection in [RULE, URL_RULE] {
            for k in self.effective(collection).into_keys() {
                add(k.split(' ').next().unwrap_or("*"));
            }
        }
        for k in self.effective(SWITCH).into_keys() {
            add(k.split(' ').nth(1).unwrap_or("*"));
        }
        for k in self.effective(TRUSTED).into_keys() {
            add(if k.contains('/') { host::of_url(k).filter(|h| host::normalize(h).is_some()).unwrap_or("*") } else { k });
        }
        sites
    }
}

fn is_comment(v: &Value) -> bool {
    v.as_str().is_some_and(|s| s.starts_with('!') || (s.starts_with('#') && !s.starts_with("##") && !s.starts_with("#@#")))
}

/// Pairs of indexes of a longest common subsequence.
fn common_subsequence(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    let start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (ma, mb) = (&a[start..a.len() - end], &b[start..b.len() - end]);
    let mut pairs: Vec<(usize, usize)> = (0..start).map(|i| (i, i)).collect();
    // Quadratic in the changed part only. For very large changes, treat it as replaced.
    if ma.len().saturating_mul(mb.len()) <= 25_000_000 {
        let width = mb.len() + 1;
        let mut length = vec![0u32; (ma.len() + 1) * width];
        for i in (0..ma.len()).rev() {
            for j in (0..mb.len()).rev() {
                length[i * width + j] = if ma[i] == mb[j] {
                    length[(i + 1) * width + j + 1] + 1
                } else {
                    length[(i + 1) * width + j].max(length[i * width + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < ma.len() && j < mb.len() {
            if ma[i] == mb[j] {
                pairs.push((start + i, start + j));
                (i, j) = (i + 1, j + 1);
            } else if length[(i + 1) * width + j] >= length[i * width + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    pairs.extend((0..end).map(|i| (a.len() - end + i, b.len() - end + i)));
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(text: &str) -> Store {
        let mut s = Store::new("dev1");
        s.set_rules_text(text, 1000).unwrap();
        s
    }

    #[test]
    fn text_round_trip() {
        let text = "cookies: * session\nno-scripting: example.com true\n* * 3p-frame block\nexample.com https://x.example/ script allow\n";
        let mut s = store(text);
        assert_eq!(s.rules_text(), text);
        // Unchanged text writes nothing.
        let before = s.save();
        s.set_rules_text(&format!("# comment\n\n{text}"), 5000).unwrap();
        assert_eq!(s.save(), before);
        // A removed line becomes a deletion.
        s.set_rules_text("* * 3p-frame block", 6000).unwrap();
        assert_eq!(s.rules_text(), "* * 3p-frame block\n");
        assert_eq!(s.records().len(), 4);
    }

    #[test]
    fn text_errors_change_nothing() {
        let mut s = store("* * 3p-frame block");
        let e = s.set_rules_text("* * image block\n\n* * oops block\n* * image allow", 2000).unwrap_err();
        assert_eq!(e.iter().map(|e| e.line).collect::<Vec<_>>(), [3, 4]);
        assert_eq!(s.rules_text(), "* * 3p-frame block\n");
    }

    #[test]
    fn rules_of_newer_versions_survive_editing() {
        let mut newer = Records::default();
        let entry = |v: &str| Entry { value: json!(v), stamp: Stamp { ms: 5, counter: 0 }, device: "new".into(), extra: Map::new() };
        newer.insert(RULE, "* * 3p-teleport", entry("block"));
        newer.insert(SWITCH, "cookies: example.com", entry("partitioned"));
        let mut s = store("* * image block");
        s.merge(&newer);
        let text = s.rules_text();
        assert!(text.contains("* * 3p-teleport block") && text.contains("cookies: example.com partitioned"));
        s.set_rules_text(&(text.clone() + "* * 3p block\n"), 9000).unwrap();
        assert!(s.rules_text().contains("3p-teleport"));
        assert_eq!(s.switch("cookies", "example.com").value, "session");
        assert!(s.set_rules_text("* * 4p-teleport block", 9000).is_err());
    }

    #[test]
    fn decision_order() {
        let mut s = store(
            "no-scripting: noscript.example true\n* * 3p-script block\nexample.com cdn.example * noop\n\
             example.com https://cdn.example/bad script block\nexample.com https://ok.example/ * allow",
        );
        s.apply(&[Change::new(TRUSTED, "trusted.example", true)], 1000).unwrap();
        let d = |page: &str, url: &str| s.decide(page, url, RequestType::Script);
        assert!(matches!(d("https://trusted.example/", "https://cdn.example/x.js"), Decision::Trusted(_)));
        assert!(matches!(d("https://noscript.example/", "https://noscript.example/x.js"), Decision::Rule(m) if m.rule == "no-scripting: noscript.example true"));
        assert!(matches!(d("https://example.com/", "https://cdn.example/x.js"), Decision::Lists(Some(_))));
        assert!(matches!(d("https://example.com/", "https://cdn.example/bad.js"), Decision::Rule(m) if m.action == Action::Block));
        assert!(matches!(d("https://example.com/", "https://ok.example/x.js"), Decision::Rule(m) if m.action == Action::Allow));
        assert!(matches!(d("https://other.org/", "https://cdn.example/x.js"), Decision::Rule(m) if m.source == "*"));
        assert_eq!(d("https://other.org/", "https://other.org/x.js"), Decision::Lists(None));
    }

    #[test]
    fn temporary_changes() {
        let mut s = store("no-scripting: * true");
        let on = Change::new(SWITCH, "no-scripting: example.com", "false");
        s.apply_temporarily(std::slice::from_ref(&on)).unwrap();
        assert_eq!(s.switch("no-scripting", "example.com").value, "false");
        assert!(!s.save().contains("example.com") && !s.rules_text().contains("example.com"));
        s.apply_temporarily(&[Change::new(SWITCH, "no-scripting: *", Value::Null)]).unwrap();
        assert_eq!(s.switch("no-scripting", "other.org").value, "false");
        s.clear_temporary();
        assert_eq!(s.switch("no-scripting", "example.com").value, "true");
        s.apply_temporarily(&[on]).unwrap();
        s.keep_temporary(2000);
        assert!(s.temporary().is_empty());
        assert!(s.rules_text().contains("no-scripting: example.com false"));
    }

    #[test]
    fn site_view_names_origins() {
        let s = store("cookies: example.com allow\n* * 3p-script block\nwww.example.com * 3p-script noop");
        let v = s.site_view("https://www.example.com/x");
        assert_eq!(v["site"], "example.com");
        assert_eq!(v["switches"]["cookies"], json!({"value": "allow", "from": "example.com"}));
        assert_eq!(v["switches"]["storage"], json!({"value": "session", "from": null}));
        assert_eq!(v["types"]["3p-script"]["action"], "noop");
        assert_eq!(v["types"]["3p-script"]["from"], "www.example.com");
        assert_eq!(v["types"]["image"], Value::Null);
    }

    #[test]
    fn invalid_changes_are_refused_as_a_whole() {
        let mut s = Store::new("d");
        let bad = [
            Change::new(RULE, "* * image", "block"),
            Change::new(SWITCH, "cookies: *", "maybe"),
        ];
        assert!(s.apply(&bad, 1).is_err());
        assert!(s.records().is_empty());
        s.apply(&[Change::new(SWITCH, "cookies:  WWW.Example.com", "allow")], 1).unwrap();
        assert_eq!(s.get(SWITCH, "cookies: www.example.com"), Some(&json!("allow")));
    }

    #[test]
    fn user_filters_keep_unchanged_records() {
        let mut s = Store::new("dev1");
        s.set_user_filters("a\nb\nc\n", 1000);
        let mut other = Store::load(&s.save(), "dev2").unwrap();
        s.set_user_filters("a\nx\nb\nc", 2000);
        other.set_user_filters("a\nb\nc\ny", 2001);
        s.merge(other.records());
        assert_eq!(s.user_filters(), "a\nx\nb\nc\ny\n");
        s.set_user_filters("c\na", 3000);
        assert_eq!(s.user_filters(), "c\na\n");
        // Insert at the same place until there is no room, which renumbers the list.
        let mut lines = vec!["first".to_string(), "last".to_string()];
        for i in 0..100 {
            lines.insert(1, format!("line {i}"));
            s.set_user_filters(&lines.join("\n"), 4000 + i);
            assert_eq!(s.user_filters(), lines.join("\n") + "\n");
        }
    }

    #[test]
    fn import_merges_or_replaces() {
        let file = crate::records::header()
            + "{\"c\":\"rule\",\"k\":\"* * image\",\"v\":\"block\"}\n\
               {\"c\":\"rule\",\"k\":\"* * nonsense\",\"v\":\"block\"}\n\
               {\"c\":\"userfilter\",\"k\":\"1\",\"v\":\"! mine\"}\n\
               {\"c\":\"userfilter\",\"k\":\"2\",\"v\":\"||a^\"}\n";
        let mut s = store("* * 3p block\ncookies: * allow");
        s.set_user_filters("||b^", 1000);
        let preview = s.import(&file, false, true, 2000).unwrap();
        assert_eq!(s.user_filters(), "||b^\n");
        let done = s.import(&file, false, false, 2000).unwrap();
        assert_eq!(preview, done);
        assert_eq!(done.changed, BTreeMap::from([("rule".into(), 1), ("userfilter".into(), 2)]));
        assert_eq!(done.errors.len(), 1);
        assert_eq!(s.user_filters(), "||b^\n! mine\n||a^\n");
        // A second import of the same file changes nothing.
        let again = s.import(&file, false, false, 3000).unwrap();
        assert!(again.changed.is_empty() && again.removed.is_empty(), "{again:?}");

        let replaced = s.import(&file, true, false, 4000).unwrap();
        assert_eq!(replaced.removed["rule"], 1);
        assert_eq!(s.rules_text(), "cookies: * allow\n* * image block\n");
        assert_eq!(s.user_filters(), "! mine\n||a^\n");
    }

    #[test]
    fn own_export_can_be_restored() {
        let mut s = store("* * 3p block");
        let backup = s.save();
        s.set_rules_text("* * 3p allow", 5000).unwrap();
        s.import(&backup, true, false, 6000).unwrap();
        assert_eq!(s.rules_text(), "* * 3p block\n");
    }

    #[test]
    fn clock_follows_other_devices() {
        let mut a = store("");
        let mut b = Store::new("b");
        b.apply(&[Change::new(SWITCH, "cookies: *", "allow")], 1_000_000).unwrap();
        a.merge(b.records());
        // The clock of `a` is behind, but its later change still wins.
        a.apply(&[Change::new(SWITCH, "cookies: *", "block")], 2000).unwrap();
        b.merge(a.records());
        assert_eq!(b.switch("cookies", "x").value, "block");
    }

    #[test]
    fn lists_sites() {
        let mut s = store("cookies: example.com allow\n* * 3p block\nexample.com * 3p noop\na.org * image block");
        s.apply(&[Change::new(TRUSTED, "https://t.example/x/*", true)], 1).unwrap();
        let sites = s.sites();
        assert_eq!(sites["example.com"], 2);
        assert_eq!(sites["a.org"], 1);
        assert_eq!(sites["t.example"], 1);
        assert_eq!(sites.len(), 3);
    }
}
