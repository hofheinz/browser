//! The portable record format (see `docs/FORMAT.md`).
//!
//! All synchronised state is a flat set of records. A *snapshot* is a text file with a header line
//! followed by one JSON object per line. The same format is used for the on-device store, for
//! exports and imports, and as the plaintext of an encrypted sync file.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fmt;

pub const FORMAT_NAME: &str = "browser-records";
pub const MAJOR: u64 = 1;
pub const MINOR: u64 = 1;

/// Deleted records are remembered this long, so that a device that was offline in the meantime
/// learns about the deletion.
pub const TOMBSTONE_LIFETIME_MS: u64 = 400 * 24 * 60 * 60 * 1000;

/// Hybrid logical clock reading: wall clock milliseconds plus a counter for ties.
///
/// Written as `2026-12-31T18:00:00.000Z-0003`, which sorts correctly as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
pub struct Stamp {
    pub ms: u64,
    pub counter: u16,
}

/// 9999-12-31T23:59:59.999Z, the last instant with a four-digit year.
const MAX_MS: u64 = 253_402_300_799_999;

impl Stamp {
    /// The stamp for a new local event at wall clock time `now_ms`, later than `self`.
    pub fn next(self, now_ms: u64) -> Self {
        let now_ms = now_ms.min(MAX_MS);
        if now_ms > self.ms {
            Self { ms: now_ms, counter: 0 }
        } else if self.counter < u16::MAX {
            Self { ms: self.ms, counter: self.counter + 1 }
        } else {
            Self { ms: (self.ms + 1).min(MAX_MS), counter: 0 }
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let b = s.as_bytes();
        if b.len() != 29 || !s.is_ascii() {
            return None;
        }
        let num = |from: usize, to: usize| -> Option<u64> {
            let part = &s[from..to];
            part.bytes().all(|c| c.is_ascii_digit()).then(|| part.parse().ok())?
        };
        for (i, c) in [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':'), (19, b'.'), (23, b'Z'), (24, b'-')] {
            if b[i] != c {
                return None;
            }
        }
        let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
        let (h, mi, sec, ms) = (num(11, 13)?, num(14, 16)?, num(17, 19)?, num(20, 23)?);
        if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 59 || y < 1970 {
            return None;
        }
        let hex = &s[25..29];
        if !hex.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) {
            return None;
        }
        let stamp = Self {
            ms: (days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + sec) * 1000 + ms,
            counter: u16::from_str_radix(hex, 16).ok()?,
        };
        // Rejects dates such as February 30th.
        (stamp.to_string() == s).then_some(stamp)
    }
}

impl fmt::Display for Stamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let secs = self.ms / 1000;
        let (y, mo, d) = civil_from_days(secs / 86_400);
        let s = secs % 86_400;
        write!(
            f,
            "{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z-{:04x}",
            s / 3600,
            s / 60 % 60,
            s % 60,
            self.ms % 1000,
            self.counter
        )
    }
}

// Howard Hinnant's calendar algorithms, for dates from 1970 on.
fn days_from_civil(y: u64, m: u64, d: u64) -> u64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + u64::from(m <= 2), m, d)
}

impl Serialize for Stamp {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Stamp {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Self::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("invalid time stamp \"{s}\"")))
    }
}

/// Everything about a record except its collection and key.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// `Value::Null` marks a deleted record.
    pub value: Value,
    pub stamp: Stamp,
    pub device: String,
    /// Fields of a newer format version. Never interpreted, always written back.
    pub extra: Map<String, Value>,
}

impl Entry {
    fn order(&self) -> (Stamp, &str) {
        (self.stamp, &self.device)
    }

    /// Whether `self` replaces `other` in a merge. The order is total: if stamp and device are
    /// equal but the content differs (which a correct client never produces), the content decides,
    /// so that merging gives the same result in every order.
    fn beats(&self, other: &Self) -> bool {
        self.order()
            .cmp(&other.order())
            .then_with(|| canonical(&self.value).cmp(&canonical(&other.value)))
            .then_with(|| {
                canonical(&Value::Object(self.extra.clone()))
                    .cmp(&canonical(&Value::Object(other.extra.clone())))
            })
            .is_gt()
    }
}

/// JSON with object keys sorted, so that equal values have equal text.
pub fn canonical(value: &Value) -> String {
    fn sort(value: &Value) -> Value {
        match value {
            Value::Object(map) => {
                let mut entries: Vec<_> = map.iter().collect();
                entries.sort_by(|a, b| a.0.cmp(b.0));
                Value::Object(entries.into_iter().map(|(k, v)| (k.clone(), sort(v))).collect())
            }
            Value::Array(items) => Value::Array(items.iter().map(sort).collect()),
            other => other.clone(),
        }
    }
    sort(value).to_string()
}

#[derive(Debug, PartialEq, Eq)]
pub enum FormatError {
    /// Not a snapshot at all.
    NotASnapshot,
    /// Written by a client with a newer, incompatible format.
    TooNew(u64),
    /// A line that is not a valid record (line number, reason).
    BadLine(usize, String),
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotASnapshot => write!(f, "this is not a browser-records file"),
            Self::TooNew(v) => write!(f, "written by a newer version (format {v}); please update"),
            Self::BadLine(n, why) => write!(f, "line {n}: {why}"),
        }
    }
}

impl std::error::Error for FormatError {}

/// A record without time stamp, from an import file. The importing client stamps it.
#[derive(Clone, Debug, PartialEq)]
pub struct Unstamped {
    pub collection: String,
    pub key: String,
    pub value: Value,
    pub extra: Map<String, Value>,
}

/// A set of records: at most one per collection and key.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Records {
    map: BTreeMap<(String, String), Entry>,
}

impl Records {
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn entry(&self, collection: &str, key: &str) -> Option<&Entry> {
        self.map.get(&(collection.into(), key.into()))
    }

    /// The value of a live record.
    pub fn get(&self, collection: &str, key: &str) -> Option<&Value> {
        self.entry(collection, key).map(|e| &e.value).filter(|v| !v.is_null())
    }

    /// Live records of a collection, sorted by key.
    pub fn list<'a>(&'a self, collection: &str) -> impl Iterator<Item = (&'a str, &'a Value)> + use<'a> {
        let collection = collection.to_string();
        let from = (collection.clone(), String::new());
        self.map
            .range(from..)
            .take_while(move |((c, _), _)| *c == collection)
            .filter(|(_, e)| !e.value.is_null())
            .map(|((_, k), e)| (k.as_str(), &e.value))
    }

    /// Names of all collections with live records.
    pub fn collections(&self) -> Vec<&str> {
        let mut names: Vec<&str> =
            self.map.iter().filter(|(_, e)| !e.value.is_null()).map(|((c, _), _)| c.as_str()).collect();
        names.dedup();
        names
    }

    pub fn latest_stamp(&self) -> Stamp {
        self.map.values().map(|e| e.stamp).max().unwrap_or_default()
    }

    /// Adds one record under the merge rule. Returns whether anything changed.
    pub fn insert(&mut self, collection: &str, key: &str, entry: Entry) -> bool {
        match self.map.entry((collection.into(), key.into())) {
            std::collections::btree_map::Entry::Vacant(v) => {
                v.insert(entry);
                true
            }
            std::collections::btree_map::Entry::Occupied(mut o) => {
                let replace = entry.beats(o.get());
                if replace {
                    o.insert(entry);
                }
                replace
            }
        }
    }

    /// Merges all records of `other`. Commutative, associative and idempotent. Returns the
    /// collections in which something changed.
    pub fn merge(&mut self, other: &Self) -> Vec<String> {
        let mut changed: Vec<String> = Vec::new();
        for ((c, k), e) in &other.map {
            if self.insert(c, k, e.clone()) && changed.last() != Some(c) {
                changed.push(c.clone());
            }
        }
        changed
    }

    /// Keeps only some records, given by collection and key.
    pub fn retain(&mut self, keep: impl Fn(&str, &str) -> bool) {
        self.map.retain(|(c, k), _| keep(c, k));
    }

    /// The same records in other collections, without those for which there is none.
    pub fn moved(&self, to: impl Fn(&str, &str, &Entry) -> Option<String>) -> Self {
        let mut result = Self::default();
        for ((c, k), e) in &self.map {
            if let Some(to) = to(c, k, e) {
                result.insert(&to, k, e.clone());
            }
        }
        result
    }

    /// Collections and keys of what was changed or deleted after a certain time.
    pub fn changed_since(&self, since: Stamp) -> impl Iterator<Item = (&str, &str)> {
        self.map.iter().filter(move |(_, e)| e.stamp > since).map(|((c, k), _)| (c.as_str(), k.as_str()))
    }

    /// Forgets deletions older than [`TOMBSTONE_LIFETIME_MS`].
    pub fn expire_tombstones(&mut self, now_ms: u64) {
        self.map
            .retain(|_, e| !e.value.is_null() || e.stamp.ms.saturating_add(TOMBSTONE_LIFETIME_MS) > now_ms);
    }

    /// Serialises all records, sorted, so that equal sets give equal files.
    pub fn to_snapshot(&self) -> String {
        self.to_snapshot_filtered(|_| true)
    }

    /// Like [`Self::to_snapshot`], restricted to some collections.
    pub fn to_snapshot_filtered(&self, keep: impl Fn(&str) -> bool) -> String {
        let mut out = header();
        for ((c, k), e) in self.map.iter().filter(|((c, _), _)| keep(c)) {
            let mut o = Map::new();
            o.insert("c".into(), json!(c));
            o.insert("k".into(), json!(k));
            o.insert("v".into(), e.value.clone());
            o.insert("t".into(), json!(e.stamp));
            o.insert("d".into(), json!(e.device));
            o.extend(e.extra.iter().map(|(k, v)| (k.clone(), v.clone())));
            out.push_str(&Value::Object(o).to_string());
            out.push('\n');
        }
        out
    }

    /// Parses a snapshot. Records without time stamp are returned separately.
    pub fn from_snapshot(text: &str) -> Result<(Self, Vec<Unstamped>), FormatError> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut lines = text.lines().enumerate();
        let head = lines
            .next()
            .and_then(|(_, l)| serde_json::from_str::<Value>(l).ok())
            .filter(|h| h["format"] == FORMAT_NAME)
            .ok_or(FormatError::NotASnapshot)?;
        match head["major"].as_u64() {
            Some(MAJOR) => {}
            Some(v) if v > MAJOR => return Err(FormatError::TooNew(v)),
            _ => return Err(FormatError::NotASnapshot),
        }

        let mut records = Self::default();
        let mut unstamped = Vec::new();
        for (i, line) in lines {
            if line.trim().is_empty() {
                continue;
            }
            let bad = |why: &str| FormatError::BadLine(i + 1, why.into());
            let Ok(Value::Object(mut o)) = serde_json::from_str::<Value>(line) else {
                return Err(bad("not a JSON object"));
            };
            let mut text = |name: &str| match o.remove(name) {
                Some(Value::String(s)) => Ok(Some(s)),
                None => Ok(None),
                Some(_) => Err(bad(&format!("\"{name}\" must be a string"))),
            };
            let collection = text("c")?.filter(|c| !c.is_empty()).ok_or_else(|| bad("missing \"c\""))?;
            let key = text("k")?.ok_or_else(|| bad("missing \"k\""))?;
            let stamp = text("t")?;
            let device = text("d")?;
            let value = o.remove("v").ok_or_else(|| bad("missing \"v\""))?;
            match (stamp, device) {
                (Some(t), Some(device)) => {
                    let stamp = Stamp::parse(&t).ok_or_else(|| bad("invalid time stamp"))?;
                    records.insert(&collection, &key, Entry { value, stamp, device, extra: o });
                }
                (None, None) => unstamped.push(Unstamped { collection, key, value, extra: o }),
                _ => return Err(bad("\"t\" and \"d\" must be given together")),
            }
        }
        Ok((records, unstamped))
    }
}

pub fn header() -> String {
    format!("{}\n", json!({"format": FORMAT_NAME, "major": MAJOR, "minor": MINOR}))
}

/// Keys for collections whose records form an ordered list (user filters).
///
/// A key is a 16-digit hexadecimal position followed by `-` and a short random suffix. Sorting by
/// key gives the order; the suffix keeps additions made on two devices at the same place apart.
pub mod order {
    const STEP: u64 = 1 << 32;

    fn position(key: &str) -> Option<u64> {
        u64::from_str_radix(key.get(..16)?, 16).ok()
    }

    /// `n` keys strictly between `before` and `after` (`None`: open end), or `None` if there is no
    /// room left, in which case the caller renumbers the list.
    pub fn between(before: Option<&str>, after: Option<&str>, n: usize, suffix: &str) -> Option<Vec<String>> {
        let n = n as u64;
        let low = match before {
            Some(k) => position(k)?,
            None => 0,
        };
        let step = match after {
            Some(k) => (position(k)?.checked_sub(low)? / (n + 1)).min(STEP),
            None => STEP.min((u64::MAX - low) / (n + 1)),
        };
        (step > 0).then(|| (1..=n).map(|i| format!("{:016x}-{suffix}", low + i * step)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(value: Value, ms: u64, device: &str) -> Entry {
        Entry { value, stamp: Stamp { ms, counter: 0 }, device: device.into(), extra: Map::new() }
    }

    #[test]
    fn stamps_round_trip_and_sort() {
        for (ms, text) in [
            (0, "1970-01-01T00:00:00.000Z-0000"),
            (951_782_400_000, "2000-02-29T00:00:00.000Z-0000"),
            (1_798_740_000_123, "2026-12-31T18:00:00.123Z-0000"),
            (MAX_MS, "9999-12-31T23:59:59.999Z-0000"),
        ] {
            assert_eq!(Stamp { ms, counter: 0 }.to_string(), text);
            assert_eq!(Stamp::parse(text), Some(Stamp { ms, counter: 0 }));
        }
        for bad in [
            "2026-02-30T00:00:00.000Z-0000",
            "2026-12-31T18:00:00.000Z-000G",
            "2026-12-31T18:00:00.000Z-00AF",
            "2026-12-31 18:00:00.000Z-0000",
            "2026-12-31T18:00:00.000Z",
            "+026-12-31T18:00:00.000Z-0000",
        ] {
            assert_eq!(Stamp::parse(bad), None, "{bad}");
        }
        let mut all: Vec<Stamp> = (0..2000u64)
            .map(|i| Stamp { ms: i.wrapping_mul(0x9E37_79B9_7F4A_7C15) % MAX_MS, counter: (i * 7919) as u16 })
            .collect();
        all.sort();
        let texts: Vec<String> = all.iter().map(Stamp::to_string).collect();
        assert!(texts.is_sorted());
        assert!(all.iter().zip(&texts).all(|(s, t)| Stamp::parse(t) == Some(*s)));
    }

    #[test]
    fn clock_never_goes_back() {
        let a = Stamp { ms: 1000, counter: 5 };
        assert_eq!(a.next(2000), Stamp { ms: 2000, counter: 0 });
        assert_eq!(a.next(500), Stamp { ms: 1000, counter: 6 });
        let full = Stamp { ms: 1000, counter: u16::MAX };
        assert_eq!(full.next(1000), Stamp { ms: 1001, counter: 0 });
        assert!(a.next(u64::MAX).to_string().len() == 29);
    }

    #[test]
    fn newest_wins_and_deletion_is_a_write() {
        let mut r = Records::default();
        assert!(r.insert("rule", "a", entry(json!("block"), 10, "x")));
        assert!(!r.insert("rule", "a", entry(json!("allow"), 9, "z")));
        assert_eq!(r.get("rule", "a"), Some(&json!("block")));
        assert!(r.insert("rule", "a", entry(Value::Null, 11, "x")));
        assert_eq!(r.get("rule", "a"), None);
        assert_eq!(r.list("rule").count(), 0);
        assert_eq!(r.len(), 1);
        r.expire_tombstones(11 + TOMBSTONE_LIFETIME_MS - 1);
        assert_eq!(r.len(), 1);
        r.expire_tombstones(11 + TOMBSTONE_LIFETIME_MS);
        assert_eq!(r.len(), 0);
    }

    #[test]
    fn merge_does_not_depend_on_order() {
        // Few keys, stamps and devices, so that ties are frequent.
        let mut seed = 1u64;
        let mut rnd = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for _ in 0..300 {
            let mut sets: Vec<Records> = Vec::new();
            for _ in 0..3 {
                let mut r = Records::default();
                for _ in 0..rnd(6) {
                    let v = [Value::Null, json!(1), json!({"a":1,"b":2})][rnd(3) as usize].clone();
                    r.insert(["c", "d"][rnd(2) as usize], ["k", "l"][rnd(2) as usize],
                        entry(v, rnd(3), ["x", "y"][rnd(2) as usize]));
                }
                sets.push(r);
            }
            let merged = |order: [usize; 3]| {
                let mut m = Records::default();
                for i in order { m.merge(&sets[i]); }
                m.to_snapshot()
            };
            let first = merged([0, 1, 2]);
            for order in [[0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
                assert_eq!(merged(order), first);
            }
            let (mut again, _) = Records::from_snapshot(&first).unwrap();
            assert!(again.merge(&sets[1]).is_empty());
            assert_eq!(again.to_snapshot(), first);
        }
    }

    #[test]
    fn unknown_content_survives() {
        let text = format!(
            "{}{}\n",
            json!({"format": FORMAT_NAME, "major": 1, "minor": 7, "note": "newer"}).to_string() + "\n",
            r#"{"c":"ext/desktop/panel","k":"x","v":{"deep":[1,{"z":null}]},"t":"2026-12-31T18:00:00.000Z-0000","d":"pc","future":{"a":1}}"#
        );
        let (r, _) = Records::from_snapshot(&text).unwrap();
        let line = r.to_snapshot().lines().nth(1).unwrap().to_string();
        assert_eq!(line, text.lines().nth(1).unwrap());
    }

    #[test]
    fn rejects_foreign_and_newer_files() {
        assert_eq!(Records::from_snapshot("").unwrap_err(), FormatError::NotASnapshot);
        assert_eq!(Records::from_snapshot("{}").unwrap_err(), FormatError::NotASnapshot);
        assert_eq!(
            Records::from_snapshot(r#"{"format":"browser-records","major":2}"#).unwrap_err(),
            FormatError::TooNew(2)
        );
        let bad = header() + r#"{"c":"rule","k":"x","v":1,"t":"2026-12-31T18:00:00.000Z-0000"}"#;
        assert!(matches!(Records::from_snapshot(&bad), Err(FormatError::BadLine(2, _))));
    }

    #[test]
    fn unstamped_records_are_kept_apart() {
        let text = header() + "{\"c\":\"rule\",\"k\":\"* * *\",\"v\":\"block\"}\n\n";
        let (r, u) = Records::from_snapshot(&text).unwrap();
        assert!(r.is_empty());
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].key, "* * *");
    }

    #[test]
    fn list_is_limited_to_its_collection() {
        let mut r = Records::default();
        for c in ["rul", "rule", "rule/x", "rulf"] {
            r.insert(c, "k", entry(json!(c), 1, "x"));
        }
        assert_eq!(r.list("rule").collect::<Vec<_>>(), [("k", &json!("rule"))]);
        assert_eq!(r.collections(), ["rul", "rule", "rule/x", "rulf"]);
    }

    #[test]
    fn ordered_keys() {
        let first = order::between(None, None, 3, "aaaa").unwrap();
        assert!(first.is_sorted());
        let mid = order::between(Some(&first[0]), Some(&first[1]), 5, "bbbb").unwrap();
        assert!(mid.is_sorted() && first[0] < mid[0] && mid[4] < first[1]);
        let end = order::between(Some(&first[2]), None, 2, "cccc").unwrap();
        assert!(first[2] < end[0] && end[0] < end[1]);
        assert_eq!(order::between(Some("0000000000000001-a"), Some("0000000000000002-a"), 1, "b"), None);
        assert_eq!(order::between(Some(&first[1]), Some(&first[0]), 1, "b"), None);
    }
}
