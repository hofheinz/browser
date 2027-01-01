//! Keys, sequences of them, and what they are bound to.
//!
//! In the configuration, a character stands for itself. Everything else is written in angle
//! brackets, with the modifiers in front: `gg`, `<Escape>`, `<Ctrl-Shift-t>`, `<Alt-1>`. Mouse
//! buttons and the wheel count as keys, except for the left button and for scrolling.

use std::collections::BTreeMap;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Name {
    Char(char),
    F(u8),
    Escape,
    Tab,
    Backspace,
    Return,
    Insert,
    Delete,
    Home,
    End,
    Left,
    Up,
    Right,
    Down,
    PageUp,
    PageDown,
    Menu,
    /// Of a keyboard or a mouse.
    Back,
    Forward,
    MouseMiddle,
    MouseRight,
    WheelUp,
    WheelDown,
}

const NAMES: &[Name] = &[
    Name::Escape,
    Name::Tab,
    Name::Backspace,
    Name::Return,
    Name::Insert,
    Name::Delete,
    Name::Home,
    Name::End,
    Name::Left,
    Name::Up,
    Name::Right,
    Name::Down,
    Name::PageUp,
    Name::PageDown,
    Name::Menu,
    Name::Back,
    Name::Forward,
    Name::MouseMiddle,
    Name::MouseRight,
    Name::WheelUp,
    Name::WheelDown,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    pub name: Name,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
    pub shift: bool,
}

impl Key {
    pub fn plain(name: Name) -> Self {
        Self { name, ctrl: false, alt: false, meta: false, shift: false }
    }

    /// The one form of keys that can be written in several ways. Without other modifiers, Shift is
    /// part of the character. With them, letters are small, and Shift only counts for letters.
    pub fn normal(mut self) -> Self {
        if let Name::Char(c) = self.name {
            let modified = self.ctrl || self.alt || self.meta;
            if modified && c.is_alphabetic() {
                self.name = Name::Char(c.to_lowercase().next().unwrap_or(c));
            } else {
                self.shift = self.shift && c == ' ';
            }
        }
        self
    }

    fn digit(&self) -> Option<u32> {
        match self.name {
            Name::Char(c) if !self.ctrl && !self.alt && !self.meta => c.to_digit(10),
            _ => None,
        }
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let modified = self.ctrl || self.alt || self.meta || self.shift;
        let name = match self.name {
            Name::Char(' ') => "Space".into(),
            Name::Char('<') => "Less".into(),
            Name::Char('>') if modified => "Greater".into(),
            Name::Char(c) if !modified => return write!(f, "{c}"),
            Name::Char(c) => c.to_string(),
            Name::F(n) => format!("F{n}"),
            n => format!("{n:?}"),
        };
        write!(f, "<")?;
        for (on, modifier) in [(self.ctrl, "Ctrl-"), (self.alt, "Alt-"), (self.meta, "Meta-"), (self.shift, "Shift-")] {
            if on {
                write!(f, "{modifier}")?;
            }
        }
        write!(f, "{name}>")
    }
}

pub fn show(keys: &[Key]) -> String {
    keys.iter().map(Key::to_string).collect()
}

fn named(text: &str) -> Option<Name> {
    let lower = text.to_ascii_lowercase();
    let mut chars = text.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return Some(Name::Char(c));
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse().ok()).filter(|n| (1..=24).contains(n)) {
        return Some(Name::F(n));
    }
    Some(match lower.as_str() {
        "space" => Name::Char(' '),
        "less" => Name::Char('<'),
        "greater" => Name::Char('>'),
        "minus" => Name::Char('-'),
        "esc" => Name::Escape,
        "enter" => Name::Return,
        "del" => Name::Delete,
        "pgup" => Name::PageUp,
        "pgdown" => Name::PageDown,
        _ => *NAMES.iter().find(|n| format!("{n:?}").eq_ignore_ascii_case(&lower))?,
    })
}

/// Reads a sequence of keys.
pub fn parse(text: &str) -> Result<Vec<Key>, String> {
    let mut keys = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        let Some(end) = after.find('>').filter(|end| c == '<' && *end > 0) else {
            keys.push(Key::plain(Name::Char(c)).normal());
            rest = after;
            continue;
        };
        let inside = &after[..end];
        rest = &after[end + 1..];
        let mut key = Key::plain(Name::Escape);
        let mut name = inside;
        while let Some((modifier, more)) = name.split_once(['-', '+']).filter(|(m, more)| !m.is_empty() && !more.is_empty()) {
            match modifier.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "c" => key.ctrl = true,
                "alt" | "a" | "mod1" => key.alt = true,
                "meta" | "super" | "windows" | "mod4" => key.meta = true,
                "shift" | "s" => key.shift = true,
                m => return Err(format!("unknown modifier \"{m}\" in <{inside}>")),
            }
            name = more;
        }
        key.name = named(name).ok_or_else(|| format!("unknown key \"{name}\" in <{inside}>"))?;
        keys.push(key.normal());
    }
    if keys.is_empty() { Err("no keys".into()) } else { Ok(keys) }
}

/// What the browser currently expects from the keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Mode {
    #[default]
    Normal,
    /// Keys go to the page, except for bound ones.
    Insert,
    /// As `Insert`, but with bindings of its own, which should be few.
    Pass,
    /// Typing in the line of the browser.
    Prompt,
    Hint,
}

impl Mode {
    pub const ALL: [Self; 5] = [Self::Normal, Self::Insert, Self::Pass, Self::Prompt, Self::Hint];

    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Insert => "insert",
            Self::Pass => "pass",
            Self::Prompt => "prompt",
            Self::Hint => "hint",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }
}

/// Commands by mode and keys.
#[derive(Clone, Debug, Default)]
pub struct Bindings {
    all: BTreeMap<(Mode, Vec<Key>), String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Match<'a> {
    None,
    /// The beginning of something longer, and maybe itself bound.
    Partial(Option<&'a str>),
    Full(&'a str),
}

impl Bindings {
    pub fn bind(&mut self, mode: Mode, keys: Vec<Key>, command: &str) {
        self.all.insert((mode, keys), command.into());
    }

    pub fn unbind(&mut self, mode: Mode, keys: &[Key]) -> bool {
        self.all.remove(&(mode, keys.to_vec())).is_some()
    }

    pub fn clear(&mut self, mode: Option<Mode>) {
        self.all.retain(|(m, _), _| mode.is_some_and(|mode| mode != *m));
    }

    pub fn list(&self, mode: Mode) -> impl Iterator<Item = (&[Key], &str)> {
        self.all.iter().filter(move |((m, _), _)| *m == mode).map(|((_, k), c)| (k.as_slice(), c.as_str()))
    }

    pub fn get(&self, mode: Mode, keys: &[Key]) -> Option<&str> {
        self.all.get(&(mode, keys.to_vec())).map(String::as_str)
    }

    fn find(&self, mode: Mode, keys: &[Key]) -> Match<'_> {
        let exact = self.get(mode, keys);
        let longer = self.list(mode).any(|(k, _)| k.len() > keys.len() && k.starts_with(keys));
        match (exact, longer) {
            (Some(c), false) => Match::Full(c),
            (_, true) => Match::Partial(exact),
            (None, false) => Match::None,
        }
    }
}

/// Keys typed so far that do not make a command yet.
#[derive(Clone, Debug, Default)]
pub struct Typed {
    count: String,
    keys: Vec<Key>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Not bound. Nothing is pending any more.
    Unbound,
    /// More keys may follow. Without them, `complete` runs after a while, if it is true.
    Waiting { complete: bool },
    Run { command: String, count: Option<u32> },
}

impl Typed {
    pub fn is_empty(&self) -> bool {
        self.count.is_empty() && self.keys.is_empty()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn show(&self) -> String {
        format!("{}{}", self.count, show(&self.keys))
    }

    fn count(&self) -> Option<u32> {
        self.count.parse().ok()
    }

    pub fn press(&mut self, key: Key, mode: Mode, bindings: &Bindings) -> Outcome {
        // Only `0` at the beginning can be anything else than part of a number, if it is bound.
        if mode == Mode::Normal
            && self.keys.is_empty()
            && let Some(digit) = key.digit()
            && self.count.len() < 6
            && (!self.count.is_empty() || bindings.find(mode, &[key]) == Match::None)
        {
            self.count.push(char::from_digit(digit, 10).unwrap_or('0'));
            return Outcome::Waiting { complete: false };
        }
        self.keys.push(key);
        match bindings.find(mode, &self.keys) {
            Match::None => {
                // In other modes, a key that does not continue a sequence can begin another one.
                let retry = self.keys.len() > 1;
                self.clear();
                if retry { self.press(key, mode, bindings) } else { Outcome::Unbound }
            }
            Match::Partial(exact) => Outcome::Waiting { complete: exact.is_some() },
            Match::Full(command) => {
                let result = Outcome::Run { command: command.into(), count: self.count() };
                self.clear();
                result
            }
        }
    }

    /// What is bound to the keys so far, if nothing else follows.
    pub fn finish(&mut self, mode: Mode, bindings: &Bindings) -> Option<(String, Option<u32>)> {
        let found = bindings.get(mode, &self.keys).map(|c| (c.to_string(), self.count()));
        self.clear();
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notation() {
        for (text, normal) in [
            ("gg", "gg"),
            ("G", "G"),
            ("<Ctrl-a>x", "<Ctrl-a>x"),
            ("<ctrl+A>", "<Ctrl-a>"),
            ("<Ctrl-Shift-T>", "<Ctrl-Shift-t>"),
            ("<C-S-t>", "<Ctrl-Shift-t>"),
            ("<Alt-1>", "<Alt-1>"),
            ("<Shift-a>", "a"),
            ("<Shift-Tab>", "<Shift-Tab>"),
            ("<esc>", "<Escape>"),
            ("<Ctrl-->", "<Ctrl-->"),
            ("<Ctrl-minus>", "<Ctrl-->"),
            ("<<", "<Less><Less>"),
            (" ", "<Space>"),
            ("<Ctrl-Space>", "<Ctrl-Space>"),
            ("<f12>", "<F12>"),
            ("ö", "ö"),
            ("<Ctrl-WheelUp>", "<Ctrl-WheelUp>"),
        ] {
            let keys = parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert_eq!(show(&keys), normal, "{text}");
            assert_eq!(parse(normal).unwrap(), keys, "{normal}");
        }
        assert!(parse("").is_err() && parse("<Hyper-a>").is_err() && parse("<Nonsense>").is_err());
    }

    fn bindings(all: &[(&str, &str)]) -> Bindings {
        let mut b = Bindings::default();
        for (k, c) in all {
            b.bind(Mode::Normal, parse(k).unwrap(), c);
        }
        b
    }

    fn types(b: &Bindings, keys: &str) -> Vec<Outcome> {
        let mut typed = Typed::default();
        parse(keys).unwrap().into_iter().map(|k| typed.press(k, Mode::Normal, b)).collect()
    }

    fn runs(command: &str, count: Option<u32>) -> Outcome {
        Outcome::Run { command: command.into(), count }
    }

    #[test]
    fn sequences_and_counts() {
        const WAIT: Outcome = Outcome::Waiting { complete: false };
        let b = bindings(&[("gg", "top"), ("gT", "left"), ("x", "close"), ("0", "start"), ("g0", "first"), ("zz", "zoom"), ("z", "short")]);
        assert_eq!(types(&b, "x"), [runs("close", None)]);
        assert_eq!(types(&b, "gT"), [WAIT, runs("left", None)]);
        assert_eq!(types(&b, "12gg"), [WAIT, WAIT, WAIT, runs("top", Some(12))]);
        assert_eq!(types(&b, "0"), [runs("start", None)]);
        assert_eq!(types(&b, "20x"), [WAIT, WAIT, runs("close", Some(20))]);
        assert_eq!(types(&b, "g0"), [WAIT, runs("first", None)]);
        assert_eq!(types(&b, "q"), [Outcome::Unbound]);
        // What does not continue a sequence begins a new one.
        assert_eq!(types(&b, "gx"), [WAIT, runs("close", None)]);
        assert_eq!(types(&b, "z"), [Outcome::Waiting { complete: true }]);
        assert_eq!(types(&b, "zz"), [Outcome::Waiting { complete: true }, runs("zoom", None)]);
    }

    #[test]
    fn a_short_binding_runs_when_nothing_follows() {
        let b = bindings(&[("z", "short"), ("zz", "zoom")]);
        let mut typed = Typed::default();
        typed.press(parse("3").unwrap()[0], Mode::Normal, &b);
        typed.press(parse("z").unwrap()[0], Mode::Normal, &b);
        assert_eq!(typed.show(), "3z");
        assert_eq!(typed.finish(Mode::Normal, &b), Some(("short".into(), Some(3))));
        assert!(typed.is_empty());
    }
}
