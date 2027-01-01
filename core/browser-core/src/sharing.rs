//! What a device shares with which others. See `docs/FORMAT.md`, section 5.5.
//!
//! For each group of records, a device chooses to share it with all devices, only with devices of
//! the same kind (phones, tablets), or not at all. Devices of one kind use collections of their own
//! in the files. What a device does not use itself, it keeps aside and passes on, so that nothing
//! is lost if the device it came from disappears, and so that the choice can be changed any time.

use crate::records::{Records, Stamp};
use crate::store::{BOOKMARK, LIST, RULE, SWITCH, TRUSTED, URL_RULE, USER_FILTER};
use crate::sync::LOCAL_PREFIX;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Where the choices are stored. Key: the group.
pub const CHOICES: &str = "local/sharing";
/// Records of others that this device does not use, under the name they have in the files.
const ASIDE: &str = "local/others/";
/// For devices of one kind: `only/<kind>/<collection>`.
const ONLY: &str = "only/";
/// Key of the kind of this device in [`CHOICES`].
const KIND: &str = "kind";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Share {
    All,
    /// With devices of the same kind.
    Kind,
    Off,
}

const TOOLBARS: &str = "toolbars";

/// The groups with their defaults, in the order in which they are shown.
pub const GROUPS: [(&str, Share); 6] = [
    ("bookmarks", Share::All),
    ("sites", Share::All),
    ("filters", Share::All),
    ("settings", Share::All),
    ("view", Share::Kind),
    (TOOLBARS, Share::Kind),
];

fn group(collection: &str, key: &str) -> Option<&'static str> {
    Some(match collection {
        SWITCH if ["zoom:", "desktop-site:"].iter().any(|n| key.starts_with(n)) => "view",
        RULE | URL_RULE | SWITCH | TRUSTED => "sites",
        LIST | USER_FILTER => "filters",
        BOOKMARK => "bookmarks",
        "setting" => "settings",
        c if c.starts_with("toolbar/") => TOOLBARS,
        // Names of devices, and what this version does not know.
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sharing {
    kind: String,
    choices: Vec<(&'static str, Share)>,
}

impl Sharing {
    pub fn of(records: &Records) -> Self {
        let choice = |group: &str| serde_json::from_value(records.get(CHOICES, group)?.clone()).ok();
        Self {
            kind: records.get(CHOICES, KIND).and_then(Value::as_str).unwrap_or("other").into(),
            choices: GROUPS.iter().map(|(g, default)| (*g, choice(g).unwrap_or(*default))).collect(),
        }
    }

    pub fn is_kind_known(records: &Records) -> bool {
        records.get(CHOICES, KIND).is_some()
    }

    pub fn kind_change(kind: &str) -> crate::store::Change {
        crate::store::Change::new(CHOICES, KIND, kind)
    }

    /// The same with another choice, or `None` if there is no such group.
    pub fn with(&self, group: &str, share: Share) -> Option<Self> {
        let mut new = self.clone();
        new.choices.iter_mut().find(|(g, _)| *g == group)?.1 = share;
        Some(new)
    }

    pub fn describe(&self) -> Value {
        let groups: Vec<Value> = self.choices.iter().map(|(g, s)| json!({"group": g, "share": s})).collect();
        json!({"kind": self.kind, "groups": groups})
    }

    /// The collection that a record of this device has in the files, or `None` if it is not shared.
    fn shared_as(&self, collection: &str, key: &str) -> Option<String> {
        if collection.starts_with(LOCAL_PREFIX) {
            return None;
        }
        let share = group(collection, key).and_then(|group| self.choices.iter().find(|(g, _)| *g == group));
        match share {
            Some((_, Share::Off)) => None,
            // They already have a collection for each kind of device.
            Some((g, Share::Kind)) if *g != TOOLBARS => Some(format!("{ONLY}{}/{collection}", self.kind)),
            _ => Some(collection.into()),
        }
    }

    /// Where a record from a file belongs in the store.
    fn stored_as(&self, collection: &str, key: &str) -> String {
        let base = match collection.strip_prefix(ONLY) {
            Some(rest) => rest.strip_prefix(&*self.kind).and_then(|r| r.strip_prefix('/')),
            None => Some(collection),
        };
        match base {
            Some(base) if self.shared_as(base, key).as_deref() == Some(collection) => base.into(),
            _ => format!("{ASIDE}{collection}"),
        }
    }

    /// What to write into the file of this device.
    pub fn outgoing(&self, records: &Records) -> Records {
        records.moved(|c, k, _| match c.strip_prefix(ASIDE) {
            Some(shared) => Some(shared.into()),
            None => self.shared_as(c, k),
        })
    }

    /// Whether [`Self::outgoing`] has anything newer.
    pub fn has_shared_since(&self, records: &Records, since: Stamp) -> bool {
        records.changed_since(since).any(|(c, k)| self.shared_as(c, k).is_some())
    }

    /// What to merge into the store.
    pub fn incoming(&self, records: &Records) -> Records {
        records.moved(|c, k, _| (!c.starts_with(LOCAL_PREFIX)).then(|| self.stored_as(c, k)))
    }

    /// Changes what `records` contain so that they fit to the choices of `self`, which so far were
    /// those of `old`. `uploaded_ms` is the time of the last upload. Returns what changed.
    pub fn replace(&self, old: &Self, records: &mut Records, uploaded_ms: u64) -> Vec<String> {
        // What was shared until now stays there for the others. Nothing else may become known.
        let aside = records.moved(|c, k, e| {
            let before = old.shared_as(c, k).filter(|_| e.stamp.ms <= uploaded_ms)?;
            (self.shared_as(c, k).as_ref() != Some(&before)).then(|| format!("{ASIDE}{before}"))
        });
        records.merge(&aside);
        // What was not used until now may be of use.
        let stored = |c: &str, k: &str| Some(self.stored_as(c.strip_prefix(ASIDE)?, k)).filter(|to| !to.starts_with(ASIDE));
        let used = records.moved(|c, k, _| stored(c, k));
        records.retain(|c, k| stored(c, k).is_none());
        records.merge(&used)
    }
}

/// Whether a collection only contains something for others.
pub fn is_aside(collection: &str) -> bool {
    collection.starts_with(ASIDE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Change, Store};

    const T: u64 = 1_800_000_000_000;

    fn store(device: &str, kind: &str, changes: &[(&str, &str, &str)]) -> Store {
        let mut s = Store::new(device);
        s.apply(&[Sharing::kind_change(kind)], T).unwrap();
        let bookmark = |c: &str, v: &str| if c == BOOKMARK { json!({"title": v}) } else { json!(v) };
        s.apply(&changes.iter().map(|(c, k, v)| Change::new(c, *k, bookmark(c, v))).collect::<Vec<_>>(), T).unwrap();
        s
    }

    fn choose(s: &mut Store, group: &str, share: Share) {
        let old = Sharing::of(s.records());
        s.share(&old.with(group, share).unwrap(), group, share, T + 2, T + 1);
    }

    /// Everything a store would upload, read by another one.
    fn transfer(from: &Store, to: &mut Store) {
        let file = Sharing::of(from.records()).outgoing(from.records());
        let incoming = Sharing::of(to.records()).incoming(&file);
        to.merge(&incoming);
    }

    fn zoom<'a>(s: &'a Store, key: &str) -> Option<&'a str> {
        s.get(SWITCH, &format!("zoom: {key}")).and_then(Value::as_str)
    }

    #[test]
    fn kinds_of_devices_keep_to_themselves() {
        let mut phone = store("a", "phone", &[(SWITCH, "zoom: *", "120"), (SWITCH, "cookies: *", "block")]);
        let mut tablet = store("b", "tablet", &[(SWITCH, "zoom: *", "90")]);
        let mut phone2 = store("c", "phone", &[]);
        transfer(&phone, &mut tablet);
        assert_eq!(zoom(&tablet, "*"), Some("90"));
        assert_eq!(tablet.get(SWITCH, "cookies: *"), Some(&json!("block")));
        // The tablet passes on what it does not use itself.
        transfer(&tablet, &mut phone2);
        assert_eq!(zoom(&phone2, "*"), Some("120"));
        transfer(&tablet, &mut phone);
        assert_eq!(zoom(&phone, "*"), Some("120"));
        // It is not shown anywhere.
        assert!(!tablet.rules_text().contains("120"));
    }

    #[test]
    fn groups_can_be_left_out() {
        let mut a = store("a", "phone", &[(BOOKMARK, "01", "A"), ("setting", "home", "x")]);
        let mut b = store("b", "phone", &[(BOOKMARK, "02", "B")]);
        let mut c = store("c", "phone", &[]);
        // Before the first upload.
        let off = Sharing::of(b.records()).with("bookmarks", Share::Off).unwrap();
        b.share(&off, "bookmarks", Share::Off, T, 0);
        transfer(&a, &mut b);
        assert_eq!(b.get("setting", "home"), Some(&json!("x")));
        assert_eq!(b.records().list(BOOKMARK).count(), 1);
        transfer(&b, &mut c);
        assert_eq!(c.records().list(BOOKMARK).map(|(k, _)| k).collect::<Vec<_>>(), ["01"]);

        // Later, both are joined.
        choose(&mut b, "bookmarks", Share::All);
        assert_eq!(b.records().list(BOOKMARK).count(), 2);
        transfer(&b, &mut a);
        assert_eq!(a.records().list(BOOKMARK).count(), 2);
        // Changing one's mind before the next upload has no consequences.
        let mut d = store("d", "phone", &[(BOOKMARK, "03", "D")]);
        for (share, now, uploaded) in [(Share::Off, T, 0), (Share::All, T + 9, T + 5), (Share::Off, T + 10, T + 5)] {
            d.share(&Sharing::of(d.records()).with("bookmarks", share).unwrap(), "bookmarks", share, now, uploaded);
        }
        assert!(Sharing::of(d.records()).outgoing(d.records()).is_empty() && d.records().list(BOOKMARK).count() == 1);
        // And apart again: what was shared stays shared, later changes do not leave the device.
        choose(&mut b, "bookmarks", Share::Off);
        b.apply(&[Change::new(BOOKMARK, "01", Value::Null)], T + 5).unwrap();
        transfer(&b, &mut a);
        assert_eq!(a.records().list(BOOKMARK).count(), 2);
        assert_eq!(b.records().list(BOOKMARK).count(), 1);
    }

    #[test]
    fn changing_the_choice_loses_nothing() {
        let mut a = store("a", "phone", &[("setting", "home", "all")]);
        let mut b = store("b", "tablet", &[]);
        transfer(&a, &mut b);
        choose(&mut b, "settings", Share::Kind);
        assert_eq!(b.get("setting", "home"), Some(&json!("all")));
        b.apply(&[Change::new("setting", "home", "tablet")], T + 5).unwrap();
        transfer(&b, &mut a);
        assert_eq!(a.get("setting", "home"), Some(&json!("all")));
        // Back to all: the newer one wins.
        choose(&mut b, "settings", Share::All);
        transfer(&b, &mut a);
        assert_eq!(a.get("setting", "home"), Some(&json!("tablet")));
    }

    #[test]
    fn toolbars_have_their_own_collections() {
        let mut a = store("a", "phone", &[("toolbar/android-phone", "bars", "x")]);
        let mut b = store("b", "phone", &[]);
        transfer(&a, &mut b);
        assert_eq!(b.get("toolbar/android-phone", "bars"), Some(&json!("x")));
        choose(&mut a, TOOLBARS, Share::Off);
        b.apply(&[Change::new("toolbar/android-phone", "bars", "y")], T + 5).unwrap();
        transfer(&b, &mut a);
        assert_eq!(a.get("toolbar/android-phone", "bars"), Some(&json!("x")));
    }

    #[test]
    fn nothing_local_leaves_or_enters() {
        let a = store("a", "phone", &[("local/x", "k", "v"), ("future", "k", "v")]);
        let sharing = Sharing::of(a.records());
        assert_eq!(sharing.outgoing(a.records()).collections(), ["future"]);
        assert!(sharing.incoming(a.records()).collections() == ["future"]);
        assert!(sharing.with("nonsense", Share::Off).is_none());
    }
}
