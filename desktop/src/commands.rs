//! Every command: what it is called, and what it accepts. Parsing and completion use only this table.
//! The manual explains what they do, and [`crate::app`] does it.

/// What can be completed for an argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hint {
    Nothing,
    OneOf(&'static [&'static str]),
    /// Something that `help` explains.
    Topic,
    Setting,
    Value,
    Address,
    Tab,
    Mode,
    Bookmark,
    Switch,
    Group,
    File,
}

#[derive(Debug)]
pub struct Opt {
    pub name: &'static str,
    /// A space if there is none.
    pub short: char,
    /// What the value is, if there is one.
    pub value: Option<&'static str>,
}

#[derive(Debug)]
pub struct Argument {
    pub name: &'static str,
    pub optional: bool,
    /// Whether there can be several, which is only possible for the last one.
    pub several: bool,
    pub hint: Hint,
}

/// What follows the arguments and is not split into words.
#[derive(Clone, Copy, Debug)]
pub enum Rest {
    None,
    /// Until ` ;; `.
    Text { name: &'static str, optional: bool, hint: Hint },
    /// Until the end of the line: a command, or several.
    Line { name: &'static str, optional: bool },
    /// Until the end of the line, and without replacing anything.
    Raw { name: &'static str, optional: bool },
}

impl Rest {
    pub fn expands(self) -> bool {
        // Commands replace variables when they run.
        matches!(self, Self::Text { .. })
    }

    pub fn required(self) -> Option<&'static str> {
        match self {
            Self::Text { name, optional: false, .. } | Self::Line { name, optional: false } | Self::Raw { name, optional: false } => Some(name),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub struct Definition {
    pub name: &'static str,
    pub options: &'static [Opt],
    pub arguments: &'static [Argument],
    pub rest: Rest,
}

impl Definition {
    /// As in the manual, which is compared with it.
    #[cfg(test)]
    pub fn usage(&self) -> String {
        let mut text = self.name.to_string();
        for o in self.options {
            let short = if o.short == ' ' { String::new() } else { format!("-{}|", o.short) };
            let value = o.value.map_or(String::new(), |v| format!("=<{v}>"));
            text += &format!(" [{short}--{}{value}]", o.name);
        }
        for a in self.arguments {
            let name = format!("<{}>{}", a.name, if a.several { "…" } else { "" });
            text += &if a.optional { format!(" [{name}]") } else { format!(" {name}") };
        }
        match self.rest {
            Rest::None => {}
            Rest::Text { name, optional: true, .. } | Rest::Line { name, optional: true } | Rest::Raw { name, optional: true } => text += &format!(" [<{name}>…]"),
            Rest::Text { name, .. } | Rest::Line { name, .. } | Rest::Raw { name, .. } => text += &format!(" <{name}>…"),
        }
        text
    }

    /// The argument at this place.
    pub fn argument(&self, n: usize) -> Option<&'static Argument> {
        self.arguments.get(n).or_else(|| self.arguments.last().filter(|a| a.several))
    }

    /// The option that is written like this.
    pub fn option(&self, name: &str) -> Option<&'static Opt> {
        self.options.iter().find(|o| name.strip_prefix("--") == Some(o.name) || (o.short != ' ' && name.strip_prefix('-').is_some_and(|n| n.chars().eq([o.short]))))
    }

    /// For completion.
    pub fn summary(&self) -> String {
        browser_manual::find("commands").and_then(|p| p.entry(self.name)).map_or(String::new(), |e| e.summary(0))
    }
}

const fn flag(name: &'static str, short: char) -> Opt {
    Opt { name, short, value: None }
}

const fn value(name: &'static str, what: &'static str) -> Opt {
    Opt { name, short: ' ', value: Some(what) }
}

const fn needed(name: &'static str, hint: Hint) -> Argument {
    Argument { name, optional: false, several: false, hint }
}

const fn maybe(name: &'static str, hint: Hint) -> Argument {
    Argument { name, optional: true, several: false, hint }
}

const fn maybe_several(name: &'static str, hint: Hint) -> Argument {
    Argument { name, optional: true, several: true, hint }
}

const fn text(name: &'static str, hint: Hint) -> Rest {
    Rest::Text { name, optional: false, hint }
}

const fn maybe_text(name: &'static str, hint: Hint) -> Rest {
    Rest::Text { name, optional: true, hint }
}

const fn command(name: &'static str, options: &'static [Opt], arguments: &'static [Argument], rest: Rest) -> Definition {
    Definition { name, options, arguments, rest }
}

use Hint::*;

pub const SCROLL: &[&str] = &["up", "down", "left", "right", "page-up", "page-down", "half-up", "half-down", "top", "bottom"];
pub const HINT_ACTIONS: &[&str] = &["follow", "tab", "background", "window", "private", "yank", "hover", "focus", "download", "prompt"];
pub const YANK: &[&str] = &["url", "title", "host", "selection", "markdown", "link"];
pub const EDIT: &[&str] = &["config", "rules", "filters", "bookmarks", "dark"];
pub const CLEAR: &[&str] = &["site", "all", "cache", "history"];
pub const LINE: &[&str] = &[
    "left", "right", "word-left", "word-right", "start", "end", "select-all", "delete-left", "delete-right", "delete-word-left", "delete-word-right", "delete-to-start", "delete-to-end", "delete-all",
    "copy", "cut", "paste", "paste-primary", "paste-deleted", "undo", "redo", "swap",
];
pub const TEXT: &[&str] = &["copy", "cut", "paste", "undo", "redo", "select-all", "unselect"];
const WHERE: [Opt; 5] = [flag("tab", 't'), flag("background", 'b'), flag("window", 'w'), flag("private", 'p'), flag("here", ' ')];
const SAVE: Opt = flag("save", ' ');
const OUTPUT: Opt = flag("output", 'o');

pub const ALL: &[Definition] = &[
    // Pages.
    command("open", &WHERE, &[], maybe_text("address", Address)),
    command("back", &[flag("tab", 't'), flag("background", 'b')], &[], Rest::None),
    command("forward", &[flag("tab", 't'), flag("background", 'b')], &[], Rest::None),
    command("reload", &[flag("force", 'f')], &[], Rest::None),
    command("stop", &[], &[], Rest::None),
    command("home", &WHERE, &[], Rest::None),
    command("up", &WHERE, &[], Rest::None),
    command("increment", &WHERE, &[maybe("by", Nothing)], Rest::None),
    command("decrement", &WHERE, &[maybe("by", Nothing)], Rest::None),
    command("save", &[value("format", "html|complete|mhtml")], &[], maybe_text("file", File)),
    command("print", &[], &[], maybe_text("file", File)),
    command("download", &[], &[], maybe_text("address", Address)),
    command("view-source", &[], &[], Rest::None),
    command("inspect", &[], &[], Rest::None),
    command("zoom", &[flag("keep", 'k')], &[maybe("change", OneOf(&["in", "out", "reset", "50", "75", "100", "125", "150", "200"]))], Rest::None),
    command("find", &[flag("backward", 'b')], &[], maybe_text("text", Nothing)),
    command("find-next", &[], &[], Rest::None),
    command("find-previous", &[], &[], Rest::None),
    command("scroll", &[], &[needed("where", OneOf(SCROLL))], Rest::None),
    command("js", &[flag("page", 'p'), flag("frames", 'f'), flag("show", 's')], &[], Rest::Raw { name: "code", optional: false }),
    // Tabs and windows.
    command("tab-close", &[], &[maybe("number", Tab)], Rest::None),
    command("tab-next", &[], &[], Rest::None),
    command("tab-previous", &[], &[], Rest::None),
    command("tab-select", &[], &[], maybe_text("number", Tab)),
    command("tab-move", &[], &[maybe("position", Nothing)], Rest::None),
    command("tab-clone", &WHERE, &[], Rest::None),
    command("tab-only", &[flag("left", 'l'), flag("right", 'r')], &[], Rest::None),
    command("tab-reopen", &[], &[], Rest::None),
    command("tab-detach", &[], &[], Rest::None),
    command("tab-mute", &[], &[], Rest::None),
    command("window-close", &[], &[], Rest::None),
    command("fullscreen", &[], &[], Rest::None),
    command("quit", &[flag("save", ' ')], &[], Rest::None),
    // Without a mouse.
    command("hint", &[flag("rapid", 'r')], &[maybe("group", Group)], Rest::Line { name: "action", optional: true }),
    command("insert", &[], &[], Rest::None),
    command("mode", &[], &[needed("mode", Mode)], Rest::None),
    command("prompt", &[value("fixed", "text"), value("label", "text")], &[], maybe_text("command", Nothing)),
    command("press", &[], &[needed("keys", Nothing)], Rest::None),
    command("keys", &[], &[needed("keys", Nothing)], Rest::None),
    command("focus-input", &[], &[], Rest::None),
    command("edit-text", &[], &[], Rest::None),
    command("escape", &[flag("empty", ' '), flag("unchanged", ' ')], &[], Rest::None),
    // In the prompt.
    command("accept", &[], &[], Rest::None),
    command("complete", &[], &[needed("direction", OneOf(&["next", "previous", "page-down", "page-up"]))], Rest::None),
    command("recall", &[], &[needed("direction", OneOf(&["older", "newer"]))], Rest::None),
    command("line", &[flag("select", ' '), flag("spaces", ' ')], &[needed("action", OneOf(LINE))], Rest::None),
    // Text.
    command("yank", &[flag("primary", 'p')], &[], maybe_text("what", OneOf(YANK))),
    command("text", &[], &[needed("action", OneOf(TEXT))], Rest::None),
    // Forms.
    command("fill", &[], &[], Rest::None),
    command("store", &[flag("update", 'u'), value("info", "text")], &[], Rest::None),
    // Sites.
    command("site", &[flag("keep", 'k'), flag("everywhere", 'e'), flag("host", ' ')], &[needed("switch", Switch), maybe_several("value", Value)], Rest::None),
    command("rule", &[flag("keep", 'k')], &[], text("rule", Nothing)),
    command("trust", &[flag("keep", 'k')], &[], Rest::None),
    command("keep-changes", &[], &[], Rest::None),
    command("forget-changes", &[], &[], Rest::None),
    command("edit", &[], &[needed("what", OneOf(EDIT))], Rest::None),
    command("lists-update", &[flag("force", 'f')], &[], Rest::None),
    command("list", &[], &[needed("name", Nothing), needed("state", OneOf(&["on", "off", "default"]))], Rest::None),
    command("clear-data", &[], &[needed("what", OneOf(CLEAR))], Rest::None),
    command("import", &[flag("replace", ' ')], &[], text("file", File)),
    command("export", &[], &[], text("file", File)),
    // Bookmarks.
    command("bookmark-add", &[value("folder", "path"), value("url", "address")], &[], maybe_text("title", Nothing)),
    command("bookmark-remove", &[], &[], maybe_text("address", Bookmark)),
    // Synchronisation.
    command("sync", &[], &[], Rest::None),
    command("sync-connect", &[], &[], Rest::None),
    command("sync-disconnect", &[], &[], Rest::None),
    command("sync-share", &[], &[needed("group", Nothing), needed("with", OneOf(&["all", "kind", "none"]))], Rest::None),
    // Configuration.
    command("set", &[SAVE, OUTPUT], &[needed("setting", Setting)], maybe_text("value", Value)),
    command("toggle", &[SAVE], &[needed("setting", Setting)], Rest::None),
    command("cycle", &[SAVE], &[needed("setting", Setting)], text("values", Nothing)),
    command("reset", &[SAVE], &[needed("setting", Setting)], Rest::None),
    command("bind", &[value("mode", "mode"), SAVE], &[needed("keys", Nothing)], Rest::Line { name: "command", optional: false }),
    command("unbind", &[value("mode", "mode"), SAVE, flag("all", ' ')], &[maybe("keys", Nothing)], Rest::None),
    command("alias", &[SAVE], &[needed("name", Nothing)], Rest::Line { name: "command", optional: false }),
    command("bar", &[value("tabs", "number"), flag("none", ' ')], &[maybe("edge", OneOf(&["top", "bottom"]))], Rest::Raw { name: "elements", optional: true }),
    command("source", &[OUTPUT], &[], text("file", File)),
    command("config-reload", &[], &[], Rest::None),
    // Programs.
    command("spawn", &[flag("shell", 's'), flag("message", 'm'), flag("commands", 'c')], &[], Rest::Raw { name: "program", optional: false }),
    command("repeat", &[], &[needed("times", Nothing)], Rest::Line { name: "command", optional: false }),
    command("again", &[], &[], Rest::None),
    command("later", &[], &[needed("seconds", Nothing)], Rest::Line { name: "command", optional: false }),
    command("message", &[flag("error", 'e')], &[], text("text", Nothing)),
    command("get", &[], &[], text("text", Nothing)),
    command("help", &[], &[maybe("about", Topic)], Rest::None),
    command("download-cancel", &[], &[maybe("number", Nothing)], Rest::None),
    command("download-open", &[], &[], maybe_text("program", Nothing)),
];

pub fn find(name: &str) -> Option<&'static Definition> {
    ALL.iter().find(|d| d.name == name)
}

/// How many letters have to change to turn one text into another.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    let mut before: Vec<usize> = Vec::new();
    let mut previous = None;
    for (i, x) in a.chars().enumerate() {
        let old = std::mem::replace(&mut row, vec![i + 1]);
        for (j, y) in b.iter().enumerate() {
            let mut best = (old[j] + usize::from(x != *y)).min(old[j + 1] + 1).min(row[j] + 1);
            // Two letters in the wrong order are one mistake.
            if j > 0 && previous == Some(*y) && x == b[j - 1] {
                best = best.min(before[j - 1] + 1);
            }
            row.push(best);
        }
        before = old;
        previous = Some(x);
    }
    row[b.len()]
}

/// The most similar name, if it is similar at all.
pub fn similar_to<'a>(name: &str, all: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let limit = (name.chars().count() / 3).clamp(1, 3);
    all.map(|n| (distance(name, n), n)).filter(|(d, _)| *d <= limit).min().map(|(_, n)| n)
}

pub fn similar(name: &str) -> Option<&'static str> {
    similar_to(name, ALL.iter().map(|d| d.name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn the_table_is_consistent() {
        let names: BTreeSet<&str> = ALL.iter().map(|d| d.name).collect();
        assert_eq!(names.len(), ALL.len());
        for d in ALL {
            let mut optional = false;
            for a in d.arguments {
                assert!(!optional || a.optional, "{}: needed after optional", d.name);
                optional |= a.optional;
            }
            let shorts: Vec<char> = d.options.iter().map(|o| o.short).filter(|c| *c != ' ').collect();
            assert_eq!(shorts.iter().collect::<BTreeSet<_>>().len(), shorts.len(), "{}", d.name);
        }
    }

    #[test]
    fn usage() {
        assert_eq!(find("bind").unwrap().usage(), "bind [--mode=<mode>] [--save] <keys> <command>…");
        assert_eq!(find("reload").unwrap().usage(), "reload [-f|--force]");
    }

    #[test]
    fn similar_names() {
        assert_eq!(similar("relaod"), Some("reload"));
        assert_eq!(similar("xyzzy"), None);
        assert_eq!((distance("ab", "ba"), distance("", "abc"), distance("kitten", "sitting")), (1, 3, 3));
    }
}
