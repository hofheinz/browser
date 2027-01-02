//! What the command `site` changes.
//!
//! Most of it are switches of the core. Two kinds of names exist only here: the opposite of one that forbids
//! something, such as `popups` for `no-popups`, and `javascript`, which is a switch and a rule at once.

use browser_core::host;
use browser_core::rules::RuleType;
use browser_core::store::{Change, RULE, SWITCH, Store};
use browser_core::switches::{self, Definition, Kind};
use serde_json::Value;

type Result<T> = std::result::Result<T, String>;

/// From the least to the most that a site may do.
pub const JAVASCRIPT: [&str; 3] = ["off", "first-party", "on"];

#[derive(Clone, Copy, Debug)]
pub enum Switch {
    Plain(&'static Definition),
    Opposite(&'static Definition),
    /// uBlock Origin has no switch with three values, but one for all scripts, and a rule for those of other
    /// sites. Kept like that, it also works there and on phones.
    Javascript,
}

impl Switch {
    pub fn find(name: &str) -> Option<Self> {
        if name == "javascript" {
            return Some(Self::Javascript);
        }
        let opposite = || switches::definition(&format!("no-{name}")).map(Self::Opposite);
        switches::definition(name).map(Self::Plain).or_else(opposite)
    }

    /// Those that are worth proposing.
    pub fn all() -> impl Iterator<Item = Self> {
        std::iter::once(Self::Javascript).chain(switches::DEFINITIONS.iter().map(Self::Plain))
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Plain(d) => d.name,
            Self::Opposite(d) => &d.name["no-".len()..],
            Self::Javascript => "javascript",
        }
    }

    /// Empty if there are too many to list them.
    pub fn values(self) -> &'static [&'static str] {
        match self {
            Self::Javascript => &JAVASCRIPT,
            Self::Opposite(_) => &["on", "off"],
            Self::Plain(Definition { kind: Kind::Bool, .. }) => &["true", "false"],
            Self::Plain(Definition { kind: Kind::OneOf(all), .. }) => all,
            Self::Plain(_) => &[],
        }
    }

    /// Those that `toggle` goes through, beginning with the one that follows all others.
    fn usual(self, now: &str) -> &'static [&'static str] {
        match self {
            Self::Plain(d) => match d.name {
                "cookies" | "storage" => &["allow", "session"],
                // Both are dark, so the other one comes first.
                "dark" if now == "force" => &["off"],
                "dark" => &["css", "off"],
                _ if matches!(d.kind, Kind::OneOf(_)) => &["allow", "block"],
                _ => self.values(),
            },
            _ => self.values(),
        }
    }

    /// The value that applies to a host.
    pub fn value(self, store: &Store, host: &str) -> String {
        match self {
            Self::Plain(d) => store.switch(d.name, host).value.into(),
            Self::Opposite(d) => if store.switches().is_on(d.name, host) { "off" } else { "on" }.into(),
            Self::Javascript if store.switches().is_on("no-scripting", host) => "off".into(),
            Self::Javascript => if store.allows_third_party_scripts(host) { "on" } else { "first-party" }.into(),
        }
    }

    /// The value as it is kept, or `None` for the default one.
    fn read(self, typed: &str) -> Result<Option<String>> {
        let is_on = match typed {
            "default" => return Ok(None),
            "on" | "true" | "yes" => Some(true),
            "off" | "false" | "no" => Some(false),
            _ => None,
        };
        let value = match (self, is_on) {
            (Self::Plain(Definition { kind: Kind::Bool, .. }), Some(on)) => on.to_string(),
            (Self::Opposite(_) | Self::Javascript, Some(on)) => if on { "on" } else { "off" }.into(),
            _ => typed.to_string(),
        };
        let is_valid = match self {
            Self::Plain(d) => d.kind.accepts(&value),
            _ => self.values().contains(&value.as_str()),
        };
        if is_valid {
            return Ok(Some(value));
        }
        let name = self.name();
        Err(match (self, self.values()) {
            (_, [first @ .., last]) => format!("{name} can be {} or {last}, but not \"{typed}\"", first.join(", ")),
            (Self::Plain(Definition { kind: Kind::Number { min, max }, .. }), _) => format!("{name} can be a number from {min} to {max}, but not \"{typed}\""),
            _ => format!("{name} cannot be \"{typed}\""),
        })
    }

    /// What to set after these values were given: the only one, or else that after the current one. This is
    /// the one of `scope`, and not of a page on which something else counts.
    pub fn next(self, store: &Store, scope: &str, typed: &[String]) -> Result<Option<String>> {
        let now = self.value(store, scope);
        let usual: Vec<String>;
        let typed = match typed {
            [] => &["toggle".to_string()],
            _ => typed,
        };
        let typed = if typed == ["toggle"] {
            usual = self.usual(&now).iter().map(|v| v.to_string()).collect();
            if usual.is_empty() {
                return Err(format!("{} needs a value", self.name()));
            }
            &usual
        } else {
            typed
        };
        // All of them, so that mistakes are noticed at once.
        let mut values = typed.iter().map(|v| self.read(v)).collect::<Result<Vec<_>>>()?;
        let is_default = values.contains(&None) && !self.is_set(store, scope);
        let at = values.iter().position(|v| if is_default { v.is_none() } else { v.as_ref() == Some(&now) });
        let next = at.map_or(0, |i| (i + 1) % values.len());
        Ok(values.swap_remove(next))
    }

    /// What has to be kept so that it has this value, whatever is set for more than `scope`.
    pub fn changes(self, scope: &str, value: Option<&str>) -> Vec<Change> {
        let switch = |name: &str, value: Option<&str>| Change::new(SWITCH, format!("{name}: {scope}"), value.map_or(Value::Null, Value::from));
        match self {
            Self::Plain(d) => vec![switch(d.name, value)],
            Self::Opposite(d) => vec![switch(d.name, value.map(|v| if v == "on" { "false" } else { "true" }))],
            Self::Javascript => {
                let off = value.map(|v| if v == "off" { "true" } else { "false" });
                let others = match value {
                    Some("first-party") => "block".into(),
                    Some("on") => "noop".into(),
                    _ => Value::Null,
                };
                vec![switch("no-scripting", off), Change::new(RULE, format!("{scope} * {}", RuleType::ThirdPartyScript.as_str()), others)]
            }
        }
    }

    /// Whether there is something for exactly this scope.
    fn is_set(self, store: &Store, scope: &str) -> bool {
        self.changes(scope, None).iter().any(|c| store.get(&c.collection, &c.key).is_some())
    }

    /// Where the value of a host comes from, or `None` if it is the one of the beginning.
    pub fn scope(self, store: &Store, host: &str) -> Option<String> {
        host::scopes(host).find(|s| self.is_set(store, s)).map(str::to_string)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(rules: &str) -> Store {
        let mut s = Store::new("device");
        s.set_rules_text(rules, 1).unwrap();
        s
    }

    fn set(s: &mut Store, name: &str, scope: &str, typed: &str) -> String {
        let switch = Switch::find(name).unwrap();
        let typed: Vec<String> = typed.split_whitespace().map(str::to_string).collect();
        let value = switch.next(s, scope, &typed).unwrap();
        s.apply(&switch.changes(scope, value.as_deref()), 2).unwrap();
        switch.value(s, scope)
    }

    #[test]
    fn names_and_values() {
        for s in Switch::all() {
            assert_eq!(Switch::find(s.name()).unwrap().name(), s.name());
            for v in s.values().iter().chain(s.usual("")) {
                assert_eq!(s.read(v).unwrap().as_deref(), Some(*v), "{}", s.name());
            }
            assert_eq!(s.read("default"), Ok(None));
        }
        let read = |name: &str, v: &str| Switch::find(name).unwrap().read(v);
        assert_eq!(read("popups", "no"), Ok(Some("off".into())));
        assert_eq!(read("no-popups", "on"), Ok(Some("true".into())));
        assert_eq!(read("javascript", "true"), Ok(Some("on".into())));
        assert_eq!(read("javascript", "sometimes").unwrap_err(), "javascript can be off, first-party or on, but not \"sometimes\"");
        assert_eq!(read("zoom", "5").unwrap_err(), "zoom can be a number from 30 to 300, but not \"5\"");
        assert!(read("cookies", "on").is_err() && read("container", "a b").is_err() && Switch::find("nonsense").is_none());
    }

    #[test]
    fn goes_from_value_to_value() {
        let mut s = store("");
        for expected in ["off", "first-party", "on", "off"] {
            assert_eq!(set(&mut s, "javascript", "a.example", ""), expected);
        }
        for (name, typed, all) in [
            ("dark", "toggle", ["css", "off", "css"]),
            ("cookies", "", ["allow", "session", "allow"]),
            ("camera", "toggle", ["allow", "block", "allow"]),
            ("popups", "", ["off", "on", "off"]),
            ("no-remote-fonts", "toggle", ["true", "false", "true"]),
            ("zoom", "120 150 100", ["120", "150", "100"]),
            // What is not among them is before the first one.
            ("storage", "block session", ["block", "session", "block"]),
        ] {
            assert_eq!(all.map(|_| set(&mut s, name, "a.example", typed)), all, "{name}");
        }
        set(&mut s, "dark", "a.example", "force");
        assert_eq!(set(&mut s, "dark", "a.example", ""), "off");

        // The default is not the same as its value.
        set(&mut s, "dark", "*", "css");
        set(&mut s, "dark", "a.example", "default");
        let has_own = |s: &Store| Switch::find("dark").unwrap().scope(s, "a.example").as_deref() == Some("a.example");
        for (value, own) in [("off", true), ("css", false), ("off", true)] {
            assert_eq!((set(&mut s, "dark", "a.example", "off default"), has_own(&s)), (value.into(), own));
        }
        let zoom = Switch::find("zoom").unwrap();
        assert!(zoom.next(&s, "*", &[]).is_err() && zoom.next(&s, "*", &["100".into(), "1".into()]).is_err());
    }

    #[test]
    fn own_values_count_more_than_those_for_all() {
        for first in JAVASCRIPT {
            for everywhere in JAVASCRIPT {
                // In both orders, and also for a host within the site.
                for reverse in [false, true] {
                    let mut s = store("");
                    let all = [("a.example", first), ("*", everywhere)];
                    for (scope, value) in if reverse { [all[1], all[0]] } else { all } {
                        set(&mut s, "javascript", scope, value);
                    }
                    let value = |host| Switch::Javascript.value(&s, host);
                    assert_eq!((value("www.a.example"), value("b.example")), (first.into(), everywhere.into()), "{}", s.rules_text());
                    // Nothing that is not needed.
                    assert_eq!(s.rules_text().lines().count(), all.iter().map(|(_, v)| if *v == "off" { 1 } else { 2 }).sum::<usize>());
                    set(&mut s, "javascript", "a.example", "default");
                    assert_eq!((Switch::Javascript.value(&s, "a.example"), Switch::Javascript.scope(&s, "a.example")), (everywhere.into(), Some("*".into())));
                }
            }
        }
        // `--everywhere` goes on from what counts everywhere.
        let mut s = store("dark: a.example off");
        assert_eq!([set(&mut s, "dark", "*", ""), set(&mut s, "dark", "*", "")], ["css", "off"]);
    }

    #[test]
    fn javascript_is_what_ublock_origin_has() {
        for (rules, value) in [
            ("no-scripting: * true\na.example * 3p-script block", "off"),
            ("* * 3p block", "first-party"),
            ("* * 3p block\n* * 3p-script noop", "on"),
            ("* * 3p-script block\na.example cdn.example * noop", "first-party"),
            ("* * 3p-script block\na.example * 3p-script allow", "on"),
        ] {
            assert_eq!(Switch::Javascript.value(&store(rules), "a.example"), value, "{rules}");
        }
        let mut s = store("");
        set(&mut s, "javascript", "a.example", "first-party");
        assert_eq!(s.rules_text(), "no-scripting: a.example false\na.example * 3p-script block\n");
    }
}
