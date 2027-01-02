//! Every setting: its name, what it accepts, and its default. The manual explains what it does.

use crate::backend::{Colour, TextSize};
use crate::{forms, language};
use browser_manual::Entry;
use regex::{Regex, RegexBuilder};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Bool,
    Number { min: f64, max: f64 },
    OneOf(&'static [&'static str]),
    Colour,
    Text,
    /// A text that is never shown.
    Secret,
    /// A list of words, where the first one can be a program.
    Words,
    /// A regular expression.
    Pattern,
}

#[derive(Debug)]
pub struct Definition {
    pub name: &'static str,
    pub kind: Kind,
    pub default: &'static str,
}

impl Definition {
    /// What the manual says. Its first paragraph is about the values, the next one about the meaning.
    pub fn help(&self) -> Option<Entry<'static>> {
        let is_it = |e: &Entry| e.name == self.name || self.name.ends_with('.') && e.name.strip_prefix(self.name).is_some_and(|n| n.starts_with('<'));
        browser_manual::find("settings")?.entries().find(is_it)
    }

    /// Whether a change only takes effect when the browser is started again.
    pub fn is_for_start(&self) -> bool {
        self.help().and_then(|e| e.paragraph(0)).is_some_and(|p| p.ends_with("Takes effect at the next start."))
    }
}

const fn def(name: &'static str, kind: Kind, default: &'static str) -> Definition {
    Definition { name, kind, default }
}

const fn number(min: f64, max: f64) -> Kind {
    Kind::Number { min, max }
}

use Kind::{Bool, OneOf, Pattern, Secret, Text, Words};

const DARK: &str = "#1d2021";
const LIGHT: &str = "#d5c4a1";

pub const ALL: &[Definition] = &[
    // Start.
    def("start-page", Text, "browser:start"),
    def("session.restore", Bool, "false"),
    def("open.address", Pattern, ADDRESS),
    def("search.default", Text, "duckduckgo"),
    def("languages", Text, "en-US,en;q=0.9"),
    def("user-agent", Text, ""),
    // Look.
    def("font", Text, "monospace 10"),
    def("bar.padding", number(0.0, 40.0), "3"),
    def("bar.side-padding", number(0.0, 100.0), "0.5"),
    def("pointer.theme", Text, ""),
    def("pointer.size", number(0.0, 512.0), "0"),
    def("window.title", Text, "{title}"),
    def("tab.text", Text, "{index}: {audio} {title}"),
    def("tab.min", number(1.0, 200.0), "8"),
    def("tab.max", number(1.0, 1000.0), "1000"),
    def("tab.gap", number(0.0, 40.0), "1"),
    def("tab.align", OneOf(&["left", "centre"]), "left"),
    def("tab.position", OneOf(&["next", "last"]), "next"),
    def("tab.after-close", OneOf(&["last-used", "left", "right"]), "last-used"),
    def("tab.close-last", OneOf(&["window", "start-page"]), "window"),
    def("completion.lines", number(0.0, 50.0), "10"),
    def("message.seconds", number(1.0, 3600.0), "5"),
    // Keys.
    def("key.timeout", number(0.0, 60000.0), "700"),
    def("prompt.position", OneOf(&["bottom", "top"]), "bottom"),
    def("prompt.paste-commands", Bool, "false"),
    def("prompt.cursor", OneOf(&["line", "block", "underline"]), "line"),
    def("prompt.cursor-width", number(1.0, 20.0), "1"),
    def("prompt.cursor-blink", number(0.0, 10000.0), "500"),
    def("insert.on-click", Bool, "true"),
    def("insert.on-focus", Bool, "false"),
    def("insert.leave-on-load", Bool, "true"),
    def("scroll.step", number(1.0, 10000.0), "60"),
    def("scroll.duration", number(0.0, 5000.0), "150"),
    // Hints.
    def("hint.letters", Text, "asdfghjkl"),
    def("hint.capitals", Bool, "false"),
    def("hint.style", Text, "background:#fabd2f;color:#1d2021;font:bold 12px monospace;padding:0 2px;border:1px solid #1d2021;border-radius:2px"),
    def("hint.typed-style", Text, "color:#9d6b00"),
    // Content.
    def("images", Bool, "true"),
    def("encrypted-first", Bool, "true"),
    def("history.days", number(0.0, 10000.0), "0"),
    def("color-scheme", OneOf(&["system", "light", "dark"]), "system"),
    def("dark.style", OneOf(&["flat", "invert", "none"]), "flat"),
    def("dark.only-bright", Bool, "true"),
    def("dark.keep", Text, ""),
    def("dark.background", Kind::Colour, DARK),
    def("dark.raised", Kind::Colour, "#32302f"),
    def("dark.foreground", Kind::Colour, LIGHT),
    def("dark.border", Kind::Colour, "#504945"),
    def("dark.link", Kind::Colour, "#83a598"),
    def("dark.visited", Kind::Colour, "#d3869b"),
    def("dark.images", number(10.0, 100.0), "85"),
    def("dark.backgrounds", number(0.0, 100.0), "10"),
    def("web.webgl", Bool, "true"),
    def("web.canvas-reading", Bool, "true"),
    def("web.canvas-acceleration", Bool, "true"),
    def("web.webrtc-public-only", Bool, "true"),
    def("web.dns-prefetch", Bool, "false"),
    def("web.clipboard-write", Bool, "false"),
    def("web.clipboard-read", Bool, "false"),
    def("web.screen-capture", Bool, "false"),
    def("web.javascript-windows", Bool, "false"),
    def("web.pdf-viewer", Bool, "true"),
    def("web.smooth-scrolling", Bool, "false"),
    def("web.scrollbars", Bool, "true"),
    def("web.back-forward-cache", Bool, "false"),
    def("web.print-background", Bool, "true"),
    def("web.font.standard", Text, ""),
    def("web.font.serif", Text, ""),
    def("web.font.sans-serif", Text, ""),
    def("web.font.fixed", Text, ""),
    def("web.font-size.default", number(0.0, 200.0), "0"),
    def("web.font-size.fixed", number(0.0, 200.0), "0"),
    def("web.font-size.minimum", number(0.0, 200.0), "0"),
    def("web.spelling", Text, ""),
    def("engine.flags", Words, ""),
    def("engine.max-age", number(0.0, 10000.0), "45"),
    // Programs.
    def("editor", Words, "xterm -e vi {file}"),
    def("file-picker", Words, ""),
    def("print.command", Words, ""),
    def("download.directory", Text, "~/Downloads"),
    def("download.ask", Bool, "true"),
    def("form.query", Words, ""),
    def("form.store", Words, ""),
    def("form.query.url", Text, "{url}"),
    def("form.store.url", Text, "{origin}"),
    def("form.eid", Text, "form.{random}"),
    def("form.fields", Words, "field.{name}:{type} field.{name} field.#{id}:{type} field.#{id} field.:{type}"),
    def("form.check", OneOf(&["origin", "host", "site"]), "origin"),
    def("form.typing", Bool, "true"),
    def("form.delay", number(0.0, 1000.0), "0"),
    // Data of others.
    def("lists.update", Bool, "true"),
    def("sync.kind", OneOf(&["webdav", "caldav", "carddav", "folder"]), "webdav"),
    def("sync.url", Text, ""),
    def("sync.user", Text, ""),
    def("sync.password", Secret, ""),
    def("sync.on-change", Bool, "true"),
    def("sync.hours", number(0.0, 10000.0), "24"),
    // Colours.
    def("color.page.background", Text, ""),
    def("color.bar.foreground", Kind::Colour, LIGHT),
    def("color.bar.background", Kind::Colour, DARK),
    def("color.url.secure", Kind::Colour, "#b8bb26"),
    def("color.url.insecure", Kind::Colour, "#fb4934"),
    def("color.url.rest", Kind::Colour, "#928374"),
    def("color.tab.foreground", Kind::Colour, "#a89984"),
    def("color.tab.background", Kind::Colour, "#32302f"),
    def("color.tab.current.foreground", Kind::Colour, "#1d2021"),
    def("color.tab.current.background", Kind::Colour, "#d5c4a1"),
    def("color.private.background", Kind::Colour, "#4c2a5a"),
    def("color.mode.foreground", Kind::Colour, DARK),
    def("color.mode.insert", Kind::Colour, "#b8bb26"),
    def("color.mode.other", Kind::Colour, "#83a598"),
    def("color.prompt.cursor", Kind::Colour, "#fbf1c7"),
    def("color.prompt.foreground", Kind::Colour, "#fbf1c7"),
    def("color.prompt.background", Kind::Colour, "#282828"),
    def("color.completion.foreground", Kind::Colour, LIGHT),
    def("color.completion.background", Kind::Colour, "#282828"),
    def("color.completion.more", Kind::Colour, "#928374"),
    def("color.completion.current.foreground", Kind::Colour, DARK),
    def("color.completion.current.background", Kind::Colour, "#83a598"),
    def("color.question.foreground", Kind::Colour, DARK),
    def("color.question.background", Kind::Colour, "#fabd2f"),
    def("color.message.foreground", Kind::Colour, "#fbf1c7"),
    def("color.message.background", Kind::Colour, "#3c5a6b"),
    def("color.error.background", Kind::Colour, "#9d0006"),
];

/// Settings with names that the user chooses.
pub const FAMILIES: &[Definition] = &[
    def("search.", Text, ""),
    def("hint.", Text, ""),
    def("handler.", Words, ""),
];

/// Members of these families that exist from the beginning.
pub const MEMBERS: &[(&str, &str)] = &[
    ("search.duckduckgo", "https://duckduckgo.com/?q={}"),
    ("hint.all", "a[href], area[href], button, select, summary, textarea, input:not([type=hidden]), iframe, label[for], [onclick], [contenteditable]:not([contenteditable=false]), [role=button], [role=link], [role=checkbox], [role=menuitem], [role=option], [role=radio], [role=switch], [role=tab], [tabindex]:not([tabindex^='-'])"),
    ("hint.links", "a[href], area[href]"),
    ("hint.inputs", "textarea, select, [contenteditable]:not([contenteditable=false]), input:not([type=hidden], [type=button], [type=submit], [type=reset], [type=image], [type=checkbox], [type=radio], [type=file])"),
    ("hint.images", "img, svg, canvas, video"),
];

pub fn find(name: &str) -> Option<&'static Definition> {
    ALL.iter().find(|d| d.name == name).or_else(|| FAMILIES.iter().find(|d| name.len() > d.name.len() && name.starts_with(d.name)))
}

/// Whether the browser can go on without a value until it is needed. A program that says what it is
/// then runs each time, and may ask the user.
pub fn is_late(name: &str) -> bool {
    matches!(name, "sync.url" | "sync.user" | "sync.password")
}

/// Whether names in braces in a value are for later, when it is used.
pub fn is_template(name: &str) -> bool {
    matches!(name, "window.title" | "tab.text" | "form.query.url" | "form.store.url" | "form.eid") || find(name).is_some_and(|d| d.kind == Kind::Words)
}

pub fn colour(text: &str) -> Option<Colour> {
    let hex = text.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some(0xff00_0000 | n),
        3 => Some(0xff00_0000 | (((n >> 8) & 15) * 0x11_0000) | (((n >> 4) & 15) * 0x1100) | ((n & 15) * 0x11)),
        _ => None,
    }
}

/// What looks like an address without a scheme: the name of a server with a dot and without digits at its
/// end, numbers of one, or any name with a port or a slash at the end, and then a path.
const ADDRESS: &str = r"(([\w-]+\.)+([^\W\d_]{2,}|xn--[\w-]+)\.?|localhost|(\d{1,3}\.){3}\d{1,3}|\[[\da-f:.]+\]|[\w.-]+:\d+)([/?#]\S*)?|\[[\da-f:.]+\]:\d+([/?#]\S*)?|[\w-]+/";

/// For a whole text, with small and capital letters alike.
pub fn pattern(text: &str) -> Result<Regex, String> {
    // Only the last line says what is wrong.
    let error = |e: regex::Error| e.to_string().lines().last().unwrap_or("").trim_start_matches("error: ").to_string();
    // On its own first, so that a bracket too many cannot end what is around it.
    Regex::new(text).map_err(error)?;
    RegexBuilder::new(&format!("^(?:{text})$")).case_insensitive(true).build().map_err(error)
}

/// Name and size of a font.
pub fn font(text: &str) -> Option<(&str, TextSize)> {
    let (families, size) = text.trim().rsplit_once(' ')?;
    let size = match size.strip_suffix("px") {
        Some(n) => TextSize::Pixels(n.parse().ok().filter(|n| (1..=300).contains(n))?),
        None => TextSize::Points(size.strip_suffix("pt").unwrap_or(size).parse().ok().filter(|n| (1.0..=200.0).contains(n))?),
    };
    (!families.trim().is_empty()).then_some((families.trim(), size))
}

/// Why a value is not acceptable, or its normal form.
pub fn check(name: &str, value: &str) -> Result<String, String> {
    let Some(d) = find(name) else {
        let all = ALL.iter().chain(MEMBERS_AS_DEFINITIONS.iter()).map(|d| d.name);
        return Err(match crate::commands::similar_to(name, all) {
            Some(other) => format!("unknown setting \"{name}\"; maybe you meant \"{other}\""),
            None => format!("unknown setting \"{name}\""),
        });
    };
    // Nobody would see why it is wrong.
    if d.kind == Secret {
        return Ok(value.into());
    }
    // Spaces around a text that is shown are there on purpose.
    let value = if matches!(name, "tab.text" | "window.title") { value } else { value.trim() };
    let wrong = |what: &str| Err(format!("{name} must be {what}, not \"{value}\""));
    match name {
        "form.query.url" | "form.store.url" => forms::check(value, Some(&forms::ADDRESS))?,
        "form.eid" => forms::check(value, Some(&forms::EID))?,
        "form.fields" => {
            language::words(value)?;
            let all = forms::formats(value);
            if all.is_empty() {
                return wrong("at least one format");
            }
            all.iter().try_for_each(|f| forms::check(f, None))?;
        }
        _ => {}
    }
    match d.kind {
        Kind::Bool => match value {
            "true" | "on" | "yes" | "1" => Ok("true".into()),
            "false" | "off" | "no" | "0" => Ok("false".into()),
            _ => wrong("true or false"),
        },
        Kind::Number { min, max } => match value.parse::<f64>() {
            Ok(n) if n >= min && n <= max => Ok(value.into()),
            _ => wrong(&format!("a number from {min} to {max}")),
        },
        Kind::OneOf(all) if !all.contains(&value) => wrong(&format!("one of {}", all.join(", "))),
        Kind::Colour if colour(value).is_none() => wrong("a colour like #1d2021"),
        Kind::Words => language::words(value).map(|_| value.into()),
        Kind::Text if name == "font" && font(value).is_none() => wrong("a name and a size, like \"monospace 10\" or \"monospace 14px\""),
        Kind::Text if name == "color.page.background" && !value.is_empty() && colour(value).is_none() => wrong("a colour like #1d2021, or nothing"),
        Kind::Text if name == "hint.letters" && (value.chars().count() < 2 || value.chars().any(char::is_whitespace)) => wrong("at least two letters"),
        Kind::Pattern => match pattern(value) {
            Ok(_) => Ok(value.into()),
            Err(e) => Err(format!("{name} must be a regular expression: {e}")),
        },
        Kind::Text if name == "search.default" && (value.contains("://") || value.contains(char::is_whitespace)) && !value.contains("{}") => {
            wrong("the name of a search engine, like w for the one in search.w, or an address that contains {}")
        }
        Kind::Text if name.starts_with("search.") && name != "search.default" && !value.is_empty() && !value.contains("{}") => wrong("an address that contains {}"),
        _ => Ok(value.into()),
    }
}

// Only so that `check` can propose them.
const MEMBERS_AS_DEFINITIONS: &[Definition] = &[def("hint.links", Text, ""), def("hint.inputs", Text, ""), def("hint.images", Text, ""), def("hint.all", Text, "")];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    /// Those that differ from the defaults.
    values: BTreeMap<String, String>,
    /// Programs whose output they are. Late ones have no value yet.
    programs: BTreeMap<String, String>,
}

impl Settings {
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        let value = check(name, value)?;
        self.values.insert(name.into(), value);
        self.programs.remove(name);
        Ok(())
    }

    /// The first line of what a program has written, as others are for people.
    pub fn set_from(&mut self, name: &str, program: &str, output: &str) -> Result<(), String> {
        self.set(name, output.lines().next().unwrap_or(""))?;
        self.programs.insert(name.into(), program.into());
        Ok(())
    }

    /// A program for a value that is not needed yet.
    pub fn set_later(&mut self, name: &str, program: &str) {
        self.values.remove(name);
        self.programs.insert(name.into(), program.into());
    }

    /// The program that has to run before this has a value.
    pub fn awaits(&self, name: &str) -> Option<&str> {
        self.program(name).filter(|_| !self.values.contains_key(name))
    }

    pub fn program(&self, name: &str) -> Option<&str> {
        self.programs.get(name).map(String::as_str)
    }

    /// For the user: the value, and where it is from.
    pub fn shown(&self, name: &str) -> String {
        let value = self.get(name);
        let quoted = language::quote(value);
        let value = match value {
            _ if find(name).is_some_and(|d| d.kind == Secret) && !value.is_empty() => "(not shown)",
            // As it has to be written in the file.
            _ if value != value.trim() => &quoted,
            _ => value,
        };
        match self.program(name) {
            Some(p) if value.is_empty() => format!("(output of {p})"),
            Some(p) => format!("{value} (output of {p})"),
            None => value.into(),
        }
    }

    pub fn reset(&mut self, name: &str) {
        self.values.remove(name);
        self.programs.remove(name);
    }

    fn builtin(name: &str) -> &'static str {
        MEMBERS.iter().find(|(n, _)| *n == name).map(|(_, v)| *v).or_else(|| find(name).map(|d| d.default)).unwrap_or("")
    }

    pub fn get<'a>(&'a self, name: &str) -> &'a str {
        debug_assert!(find(name).is_some(), "no setting {name}");
        self.values.get(name).map_or_else(|| Self::builtin(name), String::as_str)
    }

    pub fn is(&self, name: &str) -> bool {
        self.get(name) == "true"
    }

    pub fn number(&self, name: &str) -> f64 {
        self.get(name).parse().unwrap_or(0.0)
    }

    pub fn colour(&self, name: &str) -> Colour {
        colour(self.get(name)).unwrap_or(0xffff_0000)
    }

    /// Names and values of a family, without its prefix.
    pub fn family(&self, prefix: &str) -> BTreeMap<String, String> {
        let is_fixed = |name: &str| ALL.iter().any(|d| d.name == name);
        let all = MEMBERS.iter().map(|(n, v)| (*n, *v)).chain(self.values.iter().map(|(n, v)| (n.as_str(), v.as_str())));
        let mut found: BTreeMap<String, String> = all.filter(|(n, _)| !is_fixed(n)).filter_map(|(n, v)| Some((n.strip_prefix(prefix)?.into(), v.into()))).collect();
        found.retain(|_, v| !v.is_empty());
        found
    }

    /// Names of all settings that have a value or a default, in the order of the table.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = ALL.iter().map(|d| d.name.to_string()).collect();
        let others = MEMBERS.iter().map(|(n, _)| n.to_string()).chain(self.values.keys().cloned());
        for name in others {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    pub fn is_default(&self, name: &str) -> bool {
        self.get(name) == Self::builtin(name) && self.program(name).is_none()
    }

    /// Names whose values differ.
    pub fn changed(&self, other: &Self) -> Vec<String> {
        let mut names: Vec<&String> = self.values.keys().chain(other.values.keys()).collect();
        names.sort();
        names.dedup();
        names.into_iter().filter(|n| self.get(n) != other.get(n)).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn defaults_are_valid() {
        let names: BTreeSet<&str> = ALL.iter().map(|d| d.name).collect();
        assert_eq!(names.len(), ALL.len());
        for (name, value) in ALL.iter().map(|d| (d.name, d.default)).chain(MEMBERS.iter().copied()) {
            assert_eq!(check(name, value).as_deref(), Ok(value), "{name}");
        }
    }

    #[test]
    fn values() {
        let mut s = Settings::default();
        assert!(s.is("insert.on-click"));
        s.set("insert.on-click", "off").unwrap();
        assert!(!s.is("insert.on-click") && !s.is_default("insert.on-click"));
        s.reset("insert.on-click");
        assert!(s.is("insert.on-click"));
        assert_eq!(s.set("scroll.step", "much").unwrap_err(), "scroll.step must be a number from 1 to 10000, not \"much\"");
        assert!(s.set("fnt", "x").unwrap_err().contains("maybe you meant \"font\""));
        assert!(s.set("search.w", "https://w.example/").is_err() && s.set("font", "monospace").is_err());
        assert!(s.set("editor", "vi 'x").is_err() && s.set("color.bar.background", "red").is_err());
    }

    #[test]
    fn output_of_programs() {
        let mut s = Settings::default();
        s.set_from("scroll.step", "count x", "70\r\nmore\n").unwrap();
        assert_eq!((s.get("scroll.step"), s.shown("scroll.step").as_str(), s.awaits("scroll.step")), ("70", "70 (output of count x)", None));
        assert!(s.set_from("scroll.step", "count y", "much").is_err() && s.program("scroll.step") == Some("count x"));
        s.set("scroll.step", "60").unwrap();
        assert!(s.is_default("scroll.step") && s.shown("scroll.step") == "60");
        s.set("sync.user", "me").unwrap();
        s.set_later("sync.user", "pass show user");
        assert_eq!((s.get("sync.user"), s.awaits("sync.user"), s.is_default("sync.user")), ("", Some("pass show user"), false));
        assert_eq!(s.shown("sync.user"), "(output of pass show user)");
        s.reset("sync.user");
        assert!(s.awaits("sync.user").is_none() && s.is_default("sync.user"));
        // Every character counts, but nobody gets to see one.
        s.set_from("sync.password", "pass show x", " a b \nuser: me\n").unwrap();
        assert_eq!((s.get("sync.password"), s.shown("sync.password").as_str()), (" a b ", "(not shown) (output of pass show x)"));
    }

    #[test]
    fn spaces_around_texts() {
        let mut s = Settings::default();
        s.set("tab.text", "  {title}  ").unwrap();
        assert_eq!((s.get("tab.text"), s.shown("tab.text").as_str()), ("  {title}  ", "'  {title}  '"));
        s.set("start-page", " a.example ").unwrap();
        assert_eq!(s.shown("start-page"), "a.example");
    }

    #[test]
    fn families() {
        let mut s = Settings::default();
        s.set("search.w", "https://w.example/?q={}").unwrap();
        s.set("search.default", "w").unwrap();
        s.set("search.default", "https://x.example/?q={}").unwrap();
        for wrong in ["https://x.example/", "two words"] {
            assert!(s.set("search.default", wrong).unwrap_err().contains("the name of a search engine"));
        }
        assert_eq!(s.set("open.address", "a)|(b").unwrap_err(), "open.address must be a regular expression: unopened group");
        s.set("open.address", r"\S+\.(org|example)").unwrap();
        s.reset("open.address");
        assert_eq!(s.family("search.").keys().collect::<Vec<_>>(), ["duckduckgo", "w"]);
        assert!(s.family("hint.").contains_key("links") && !s.family("hint.").contains_key("letters"));
        s.set("search.duckduckgo", "").unwrap();
        assert_eq!(s.family("search.").len(), 1);
        let mut t = s.clone();
        t.set("search.v", "https://v.example/{}").unwrap();
        t.reset("search.w");
        assert_eq!(s.changed(&t), ["search.v", "search.w"]);
    }

    #[test]
    fn colours_and_fonts() {
        assert_eq!((colour("#1d2021"), colour("#abc")), (Some(0xff1d_2021), Some(0xffaa_bbcc)));
        assert!(colour("1d2021").is_none() && colour("#+d2021").is_none() && colour("#ääää").is_none());
        assert_eq!(font("DejaVu Sans Mono, monospace 10.5"), Some(("DejaVu Sans Mono, monospace", TextSize::Points(10.5))));
        assert_eq!((font("monospace 12pt"), font("x 15px")), (Some(("monospace", TextSize::Points(12.0))), Some(("x", TextSize::Pixels(15)))));
        assert!(font("x 1.5px").is_none() && font("x 0").is_none() && font("12px").is_none());
    }
}
