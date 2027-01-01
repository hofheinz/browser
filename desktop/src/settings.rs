//! Every setting: its name, what it accepts, its default, and what it does in words.

use crate::backend::Colour;
use crate::language;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Bool,
    Number { min: f64, max: f64 },
    OneOf(&'static [&'static str]),
    Colour,
    Text,
    /// A list of words, where the first one can be a program.
    Words,
}

#[derive(Debug)]
pub struct Definition {
    pub name: &'static str,
    pub kind: Kind,
    pub default: &'static str,
    pub help: &'static str,
}

const fn def(name: &'static str, kind: Kind, default: &'static str, help: &'static str) -> Definition {
    Definition { name, kind, default, help }
}

const fn number(min: f64, max: f64) -> Kind {
    Kind::Number { min, max }
}

use Kind::{Bool, OneOf, Text, Words};

const DARK: &str = "#1d2021";
const LIGHT: &str = "#d5c4a1";

pub const ALL: &[Definition] = &[
    // Start.
    def("start-page", Text, "browser:start", "Address of new tabs."),
    def("session.restore", Bool, "false", "Whether to open the tabs of the last time again."),
    def("search.default", Text, "duckduckgo", "Search engine for words without the name of one."),
    def("languages", Text, "en-US,en;q=0.9", "What pages are told about your languages. The fewer others have it, the easier you are to recognise. Needs a restart."),
    def("user-agent", Text, "", "What pages are told about the browser. Empty: what the engine says, without the name of QtWebEngine. Needs a restart."),
    // Look.
    def("font", Text, "monospace 10", "Font of all bars: one or more names, separated by commas, then the size in points."),
    def("bar.padding", number(0.0, 40.0), "3", "Pixels above and below the text of bars."),
    def("window.title", Text, "{title}", "Title of the window."),
    def("tab.text", Text, "{index}: {audio} {title}", "Text of a tab."),
    def("tab.min", number(1.0, 200.0), "8", "Smallest width of a tab, in characters. If there is not enough space, only the tabs around the current one are shown."),
    def("tab.max", number(1.0, 1000.0), "1000", "Largest width of a tab, in characters."),
    def("tab.align", OneOf(&["left", "centre"]), "left", "Where the text of a tab is."),
    def("tab.position", OneOf(&["next", "last"]), "next", "Where tabs opened from a page appear."),
    def("tab.after-close", OneOf(&["last-used", "left", "right"]), "last-used", "Which tab is shown after the current one was closed."),
    def("tab.close-last", OneOf(&["window", "start-page"]), "window", "What happens if the only tab is closed."),
    def("completion.lines", number(0.0, 50.0), "10", "How many proposals are shown."),
    def("message.seconds", number(1.0, 3600.0), "5", "How long messages are shown."),
    // Keys.
    def("key.timeout", number(0.0, 60000.0), "700", "Milliseconds after which keys that are also the beginning of others take effect."),
    def("prompt.paste-commands", Bool, "false", "Whether commands, options and scripts can be pasted into the prompt, and not only values for them. Pages can change what is copied."),
    def("insert.on-click", Bool, "true", "Whether a click into a text field changes to insert mode."),
    def("insert.on-focus", Bool, "false", "Whether insert mode also begins if the page itself puts the cursor into a field."),
    def("insert.leave-on-load", Bool, "true", "Whether insert mode ends when another page loads."),
    def("scroll.step", number(1.0, 10000.0), "60", "Pixels for each scroll command."),
    // Hints.
    def("hint.letters", Text, "asdfghjkl", "Letters for labels."),
    def("hint.capitals", Bool, "false", "Whether labels are shown in capitals."),
    def("hint.style", Text, "background:#fabd2f;color:#1d2021;font:bold 12px monospace;padding:0 2px;border:1px solid #1d2021;border-radius:2px", "Look of labels, in CSS."),
    def("hint.typed-style", Text, "color:#9d6b00", "Look of the letters already typed, in CSS."),
    // Content.
    def("images", Bool, "true", "Whether to load images."),
    def("encrypted-first", Bool, "true", "Whether to try https: first if a link says http:. Sites with the switch allow-http are not affected."),
    def("history.days", number(0.0, 10000.0), "0", "How many days to remember visited pages, for completion. 0: only until the browser ends, and never on the disk."),
    def("web.webgl", Bool, "true", "3D graphics. A large area for attacks, and a way to recognise devices."),
    def("web.canvas-reading", Bool, "true", "Whether pages can read what they have drawn. Used to recognise devices, but also by image editors."),
    def("web.canvas-acceleration", Bool, "true", "Drawing with the graphics processor."),
    def("web.webrtc-public-only", Bool, "true", "Whether video calls hide addresses of the local network."),
    def("web.dns-prefetch", Bool, "false", "Whether to look up names of links before they are followed."),
    def("web.clipboard-write", Bool, "false", "Whether pages can change the clipboard without a question, after a click."),
    def("web.clipboard-read", Bool, "false", "Whether pages can paste by themselves."),
    def("web.screen-capture", Bool, "false", "Whether pages can ask for pictures of the screen."),
    def("web.javascript-windows", Bool, "false", "Whether pages can open windows without a click."),
    def("web.pdf-viewer", Bool, "true", "Whether PDF files are shown. Otherwise, they are downloaded."),
    def("web.smooth-scrolling", Bool, "false", "Animated scrolling."),
    def("web.scrollbars", Bool, "true", "Whether pages have scroll bars."),
    def("web.back-forward-cache", Bool, "false", "Whether pages stay in memory to go back to them faster."),
    def("web.print-background", Bool, "true", "Whether colours and images behind text are printed."),
    def("web.font.standard", Text, "", "Font for pages that do not choose one."),
    def("web.font.serif", Text, "", "Font for pages that ask for serifs."),
    def("web.font.sans-serif", Text, "", "Font for pages that ask for no serifs."),
    def("web.font.fixed", Text, "", "Font for pages that ask for letters of the same width."),
    def("web.font-size.default", number(0.0, 200.0), "0", "Size of text in pixels, if pages do not choose one. 0: that of the engine."),
    def("web.font-size.fixed", number(0.0, 200.0), "0", "The same for letters of the same width."),
    def("web.font-size.minimum", number(0.0, 200.0), "0", "Smallest size of text."),
    def("web.spelling", Text, "", "Languages to check the spelling in, such as \"en-US de-DE\". Needs dictionaries for QtWebEngine."),
    def("engine.flags", Words, "", "Further options for Chromium. Needs a restart."),
    def("engine.max-age", number(0.0, 10000.0), "45", "Days without an update of the engine after which to warn. 0: never."),
    // Programs.
    def("editor", Words, "xterm -e vi {file}", "Program for text. It must not end before the file is closed."),
    def("file-picker", Words, "", "Program to choose files for pages. It writes their paths, one per line. Empty: type the path."),
    def("print.command", Words, "", "Program that prints {file}, a PDF. Empty: only files can be written."),
    def("download.directory", Text, "~/Downloads", "Where downloads go."),
    def("download.ask", Bool, "true", "Whether to ask for the name of each download."),
    def("form.query", Words, "", "Program that writes the contents of a form, as JSON. Gets the address as {url} or {origin}, as $BROWSER_URL, and on standard input."),
    def("form.store", Words, "", "Program that stores the contents of a form. Gets JSON on standard input."),
    def("form.check", OneOf(&["origin", "site"]), "origin", "When to fill a form without a question: if the entry is for the same origin, or for the same site, such as login.example.org and www.example.org."),
    // Data of others.
    def("lists.update", Bool, "true", "Whether to update filter lists by itself."),
    def("sync.kind", OneOf(&["webdav", "caldav", "carddav", "folder"]), "webdav", "Where synchronised data are."),
    def("sync.url", Text, "", "Address, or path of the folder, for synchronisation. Empty: off."),
    def("sync.user", Text, "", "Name of the user on the server."),
    def("sync.password", Words, "", "Program that writes the password for the server. Empty: ask when it is needed."),
    def("sync.on-change", Bool, "true", "Whether to synchronise a minute after a change."),
    def("sync.hours", number(0.0, 10000.0), "24", "Synchronise after so many hours. 0: never by itself."),
    // Colours.
    def("color.bar.foreground", Kind::Colour, LIGHT, "Text of bars."),
    def("color.bar.background", Kind::Colour, DARK, "Background of bars."),
    def("color.url.secure", Kind::Colour, "#b8bb26", "Host in an encrypted address."),
    def("color.url.insecure", Kind::Colour, "#fb4934", "Host in an address without encryption."),
    def("color.url.rest", Kind::Colour, "#928374", "Everything else in an address."),
    def("color.tab.foreground", Kind::Colour, "#a89984", "Text of tabs."),
    def("color.tab.background", Kind::Colour, "#32302f", "Background of tabs."),
    def("color.tab.current.foreground", Kind::Colour, "#1d2021", "Text of the current tab."),
    def("color.tab.current.background", Kind::Colour, "#d5c4a1", "Background of the current tab."),
    def("color.private.background", Kind::Colour, "#4c2a5a", "Background of bars in private windows."),
    def("color.mode.foreground", Kind::Colour, DARK, "Text of the element mode."),
    def("color.mode.insert", Kind::Colour, "#b8bb26", "Background of the element mode, if keys go to the page."),
    def("color.mode.other", Kind::Colour, "#83a598", "Background of the element mode otherwise."),
    def("color.prompt.foreground", Kind::Colour, "#fbf1c7", "Text of the line for typing."),
    def("color.prompt.background", Kind::Colour, "#282828", "Background of the line for typing."),
    def("color.completion.foreground", Kind::Colour, LIGHT, "Text of proposals."),
    def("color.completion.background", Kind::Colour, "#282828", "Background of proposals."),
    def("color.completion.more", Kind::Colour, "#928374", "Explanations next to proposals."),
    def("color.completion.current.foreground", Kind::Colour, DARK, "Text of the chosen proposal."),
    def("color.completion.current.background", Kind::Colour, "#83a598", "Background of the chosen proposal."),
    def("color.question.foreground", Kind::Colour, DARK, "Text of questions."),
    def("color.question.background", Kind::Colour, "#fabd2f", "Background of questions."),
    def("color.message.foreground", Kind::Colour, "#fbf1c7", "Text of messages."),
    def("color.message.background", Kind::Colour, "#3c5a6b", "Background of messages."),
    def("color.error.background", Kind::Colour, "#9d0006", "Background of error messages."),
];

/// Settings with names that the user chooses.
pub const FAMILIES: &[Definition] = &[
    def("search.", Text, "", "Search engine: an address with {} for the words. \"set search.w …\" makes \"open w browser\" search there."),
    def("hint.", Text, "", "Group of hints: a CSS selector for what gets a label."),
    def("handler.", Words, "", "Program for links with this scheme, such as handler.mailto. Gets the link as {url}. Without one, such links do nothing."),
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

/// Whether names in braces in a value are for later, when it is used.
pub fn is_template(name: &str) -> bool {
    matches!(name, "window.title" | "tab.text") || find(name).is_some_and(|d| d.kind == Kind::Words)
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

/// Name and size of a font.
pub fn font(text: &str) -> Option<(&str, f64)> {
    let (families, size) = text.trim().rsplit_once(' ')?;
    let size = size.strip_suffix("pt").unwrap_or(size).parse().ok()?;
    (!families.trim().is_empty() && (1.0..=200.0).contains(&size)).then_some((families.trim(), size))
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
    let value = value.trim();
    let wrong = |what: &str| Err(format!("{name} must be {what}, not \"{value}\""));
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
        Kind::Text if name == "font" && font(value).is_none() => wrong("a name and a size, like \"monospace 10\""),
        Kind::Text if name == "hint.letters" && (value.chars().count() < 2 || value.chars().any(char::is_whitespace)) => wrong("at least two letters"),
        Kind::Text if name.starts_with("search.") && name != "search.default" && !value.is_empty() && !value.contains("{}") => wrong("an address that contains {}"),
        _ => Ok(value.into()),
    }
}

// Only so that `check` can propose them.
const MEMBERS_AS_DEFINITIONS: &[Definition] = &[def("hint.links", Text, "", ""), def("hint.inputs", Text, "", ""), def("hint.images", Text, "", ""), def("hint.all", Text, "", "")];

/// The values that differ from the defaults.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings(BTreeMap<String, String>);

impl Settings {
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        let value = check(name, value)?;
        self.0.insert(name.into(), value);
        Ok(())
    }

    pub fn reset(&mut self, name: &str) {
        self.0.remove(name);
    }

    fn builtin(name: &str) -> &'static str {
        MEMBERS.iter().find(|(n, _)| *n == name).map(|(_, v)| *v).or_else(|| find(name).map(|d| d.default)).unwrap_or("")
    }

    pub fn get<'a>(&'a self, name: &str) -> &'a str {
        debug_assert!(find(name).is_some(), "no setting {name}");
        self.0.get(name).map_or_else(|| Self::builtin(name), String::as_str)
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
        let all = MEMBERS.iter().map(|(n, v)| (*n, *v)).chain(self.0.iter().map(|(n, v)| (n.as_str(), v.as_str())));
        let mut found: BTreeMap<String, String> = all.filter(|(n, _)| !is_fixed(n)).filter_map(|(n, v)| Some((n.strip_prefix(prefix)?.into(), v.into()))).collect();
        found.retain(|_, v| !v.is_empty());
        found
    }

    /// Names of all settings that have a value or a default, in the order of the table.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = ALL.iter().map(|d| d.name.to_string()).collect();
        let others = MEMBERS.iter().map(|(n, _)| n.to_string()).chain(self.0.keys().cloned());
        for name in others {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    pub fn is_default(&self, name: &str) -> bool {
        self.get(name) == Self::builtin(name)
    }

    /// Names whose values differ.
    pub fn changed(&self, other: &Self) -> Vec<String> {
        let mut names: Vec<&String> = self.0.keys().chain(other.0.keys()).collect();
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
    fn families() {
        let mut s = Settings::default();
        s.set("search.w", "https://w.example/?q={}").unwrap();
        s.set("search.default", "w").unwrap();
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
        assert_eq!(font("DejaVu Sans Mono, monospace 10.5"), Some(("DejaVu Sans Mono, monospace", 10.5)));
        assert_eq!(font("monospace 12pt"), Some(("monospace", 12.0)));
    }
}
