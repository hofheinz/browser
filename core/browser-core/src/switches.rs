//! Site switches: named settings with a value per host.
//!
//! ```text
//! no-scripting: example.com true        (uBO)
//! cookies: * session                    (ours)
//! ```
//!
//! The most specific host wins, as for uBO's per-site switches. A switch without any matching rule
//! has a built-in value.

use crate::{host, rules::scope};
use std::collections::HashMap;
use std::fmt;

/// Which values a switch accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bool,
    OneOf(&'static [&'static str]),
    Number { min: u32, max: u32 },
    /// A short name (letters, digits, `-`, `_`).
    Name,
}

#[derive(Debug)]
pub struct Definition {
    pub name: &'static str,
    pub kind: Kind,
    /// Value if no rule applies.
    pub builtin: &'static str,
}

const LIFETIME: Kind = Kind::OneOf(&["allow", "session", "block"]);
const PERMISSION: Kind = Kind::OneOf(&["ask", "allow", "block"]);

pub const DEFINITIONS: &[Definition] = &[
    // uBlock Origin's switches.
    Definition { name: "no-scripting", kind: Kind::Bool, builtin: "false" },
    Definition { name: "no-popups", kind: Kind::Bool, builtin: "false" },
    Definition { name: "no-cosmetic-filtering", kind: Kind::Bool, builtin: "false" },
    Definition { name: "no-remote-fonts", kind: Kind::Bool, builtin: "false" },
    Definition { name: "no-large-media", kind: Kind::Bool, builtin: "false" },
    Definition { name: "no-csp-reports", kind: Kind::Bool, builtin: "true" },
    Definition { name: "no-strict-blocking", kind: Kind::Bool, builtin: "false" },
    // Ours. Names must never collide with a uBO switch.
    Definition { name: "cookies", kind: LIFETIME, builtin: "session" },
    Definition { name: "3p-cookies", kind: Kind::OneOf(&["allow", "block"]), builtin: "block" },
    Definition { name: "storage", kind: LIFETIME, builtin: "session" },
    Definition { name: "container", kind: Kind::Name, builtin: "none" },
    Definition { name: "allow-http", kind: Kind::Bool, builtin: "false" },
    Definition { name: "no-autoplay", kind: Kind::Bool, builtin: "true" },
    Definition { name: "dark", kind: Kind::OneOf(&["off", "auto", "force", "css"]), builtin: "auto" },
    Definition { name: "zoom", kind: Kind::Number { min: 30, max: 300 }, builtin: "100" },
    Definition { name: "desktop-site", kind: Kind::Bool, builtin: "false" },
    Definition { name: "camera", kind: PERMISSION, builtin: "ask" },
    Definition { name: "microphone", kind: PERMISSION, builtin: "ask" },
    Definition { name: "location", kind: PERMISSION, builtin: "ask" },
    Definition { name: "protected-media", kind: PERMISSION, builtin: "ask" },
];

pub fn definition(name: &str) -> Option<&'static Definition> {
    DEFINITIONS.iter().find(|d| d.name == name)
}

impl Kind {
    pub fn accepts(self, value: &str) -> bool {
        match self {
            Self::Bool => matches!(value, "true" | "false"),
            Self::OneOf(values) => values.contains(&value),
            Self::Number { min, max } => {
                value.len() <= 9
                    && !value.starts_with('0')
                    && value.bytes().all(|b| b.is_ascii_digit())
                    && value.parse::<u32>().is_ok_and(|n| (min..=max).contains(&n))
            }
            Self::Name => is_name(value),
        }
    }

    fn describe(self) -> String {
        match self {
            Self::Bool => "true or false".into(),
            Self::OneOf(values) => values.join(", "),
            Self::Number { min, max } => format!("a number from {min} to {max}"),
            Self::Name => "a name of letters, digits, - and _".into(),
        }
    }
}

fn is_name(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switch {
    pub name: String,
    pub host: String,
    pub value: String,
}

impl fmt::Display for Switch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {} {}", self.name, self.host, self.value)
    }
}

impl Switch {
    /// Record key: `<name>: <host>`.
    pub fn key(&self) -> String {
        format!("{}: {}", self.name, self.host)
    }

    /// `true` if this version knows the switch. Unknown switches are kept but have no effect.
    pub fn is_known(&self) -> bool {
        definition(&self.name).is_some()
    }

    pub fn looks_like_one(line: &str) -> bool {
        line.split_whitespace().next().is_some_and(|w| w.ends_with(':') && w.len() > 1)
    }

    pub fn parse(line: &str) -> Result<Self, String> {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let [name, target, value] = parts[..] else {
            return Err("expected: <switch>: <host> <value>".into());
        };
        let name = name.strip_suffix(':').ok_or("a switch name must end with a colon")?;
        if !is_name(name) {
            return Err(format!("invalid switch name \"{name}\""));
        }
        let target = scope(target).ok_or_else(|| format!("invalid host \"{target}\""))?;
        if let Some(def) = definition(name) {
            if !def.kind.accepts(value) {
                return Err(format!("{name} must be {}", def.kind.describe()));
            }
        }
        Ok(Self { name: name.into(), host: target, value: value.into() })
    }
}

/// An evaluated switch and where the value came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value<'a> {
    pub value: &'a str,
    /// Host of the rule, `None` for the built-in value.
    pub from: Option<&'a str>,
}

#[derive(Default, Clone, Debug)]
pub struct SwitchSet {
    /// name -> host -> value
    values: HashMap<String, HashMap<String, String>>,
}

impl SwitchSet {
    pub fn insert(&mut self, switch: &Switch) {
        self.values
            .entry(switch.name.clone())
            .or_default()
            .insert(switch.host.clone(), switch.value.clone());
    }

    /// Value of a known switch for a host.
    pub fn get<'a>(&'a self, name: &str, host: &'a str) -> Value<'a> {
        if let Some(by_host) = self.values.get(name) {
            for scope in host::scopes(host) {
                if let Some(value) = by_host.get(scope) {
                    return Value { value, from: Some(scope) };
                }
            }
        }
        Value { value: definition(name).map_or("", |d| d.builtin), from: None }
    }

    pub fn is_on(&self, name: &str, host: &str) -> bool {
        self.get(name, host).value == "true"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_values_are_valid() {
        for d in DEFINITIONS {
            assert!(d.kind.accepts(d.builtin), "{}", d.name);
            assert!(is_name(d.name));
        }
    }

    #[test]
    fn parses() {
        assert_eq!(Switch::parse("cookies: * session").unwrap().to_string(), "cookies: * session");
        assert_eq!(Switch::parse("zoom: Example.com 120").unwrap().key(), "zoom: example.com");
        let unknown = Switch::parse("future-thing: example.com whatever").unwrap();
        assert!(!unknown.is_known());
        for bad in ["cookies: *", "cookies: * maybe", "zoom: * 5", "zoom: * 0100", "cookies * block", ": * x", "no-popups: * yes"] {
            assert!(Switch::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn most_specific_host_wins() {
        let mut s = SwitchSet::default();
        for l in ["cookies: * block", "cookies: example.com allow", "cookies: a.example.com session"] {
            s.insert(&Switch::parse(l).unwrap());
        }
        assert_eq!(s.get("cookies", "x.a.example.com"), Value { value: "session", from: Some("a.example.com") });
        assert_eq!(s.get("cookies", "b.example.com"), Value { value: "allow", from: Some("example.com") });
        assert_eq!(s.get("cookies", "other.org"), Value { value: "block", from: Some("*") });
        assert_eq!(s.get("storage", "other.org"), Value { value: "session", from: None });
    }

    #[test]
    fn explicit_false_overrides_parent() {
        let mut s = SwitchSet::default();
        s.insert(&Switch::parse("no-scripting: * true").unwrap());
        s.insert(&Switch::parse("no-scripting: example.com false").unwrap());
        assert!(s.is_on("no-scripting", "other.org"));
        assert!(!s.is_on("no-scripting", "www.example.com"));
    }
}
