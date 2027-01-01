//! Every command: what it is called, what it accepts, and what it does in words. Parsing, help and
//! completion use only this table. [`crate::app`] contains what they do.

/// What can be completed for an argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hint {
    Nothing,
    OneOf(&'static [&'static str]),
    Command,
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
    /// The first sentence is shown by completion.
    pub help: &'static str,
}

impl Definition {
    pub fn usage(&self) -> String {
        let mut text = self.name.to_string();
        for o in self.options {
            let short = if o.short == ' ' { String::new() } else { format!("-{}|", o.short) };
            let value = o.value.map_or(String::new(), |v| format!("=<{v}>"));
            text += &format!(" [{short}--{}{value}]", o.name);
        }
        for a in self.arguments {
            text += &if a.optional { format!(" [<{}>]", a.name) } else { format!(" <{}>", a.name) };
        }
        match self.rest {
            Rest::None => {}
            Rest::Text { name, optional: true, .. } | Rest::Line { name, optional: true } | Rest::Raw { name, optional: true } => text += &format!(" [<{name}>…]"),
            Rest::Text { name, .. } | Rest::Line { name, .. } | Rest::Raw { name, .. } => text += &format!(" <{name}>…"),
        }
        text
    }

    /// The option that is written like this.
    pub fn option(&self, name: &str) -> Option<&'static Opt> {
        self.options.iter().find(|o| name.strip_prefix("--") == Some(o.name) || (o.short != ' ' && name.strip_prefix('-').is_some_and(|n| n.chars().eq([o.short]))))
    }

    pub fn summary(&self) -> &'static str {
        self.help.split_once(". ").map_or(self.help, |(first, _)| first).trim_end_matches('.')
    }
}

const fn flag(name: &'static str, short: char) -> Opt {
    Opt { name, short, value: None }
}

const fn value(name: &'static str, what: &'static str) -> Opt {
    Opt { name, short: ' ', value: Some(what) }
}

const fn needed(name: &'static str, hint: Hint) -> Argument {
    Argument { name, optional: false, hint }
}

const fn maybe(name: &'static str, hint: Hint) -> Argument {
    Argument { name, optional: true, hint }
}

const fn text(name: &'static str, hint: Hint) -> Rest {
    Rest::Text { name, optional: false, hint }
}

const fn maybe_text(name: &'static str, hint: Hint) -> Rest {
    Rest::Text { name, optional: true, hint }
}

const fn command(name: &'static str, options: &'static [Opt], arguments: &'static [Argument], rest: Rest, help: &'static str) -> Definition {
    Definition { name, options, arguments, rest, help }
}

use Hint::*;

pub const SCROLL: &[&str] = &["up", "down", "left", "right", "page-up", "page-down", "half-up", "half-down", "top", "bottom"];
pub const HINT_ACTIONS: &[&str] = &["follow", "tab", "background", "window", "private", "yank", "hover", "focus", "download", "prompt"];
pub const YANK: &[&str] = &["url", "title", "host", "selection", "markdown", "link"];
pub const EDIT: &[&str] = &["config", "rules", "filters", "bookmarks"];
pub const CLEAR: &[&str] = &["site", "all", "cache", "history"];
pub const TEXT: &[&str] = &["copy", "cut", "paste", "undo", "redo", "select-all", "unselect"];
const WHERE: [Opt; 5] = [flag("tab", 't'), flag("background", 'b'), flag("window", 'w'), flag("private", 'p'), flag("here", ' ')];
const SAVE: Opt = flag("save", ' ');

pub const ALL: &[Definition] = &[
    // Pages.
    command("open", &WHERE, &[], maybe_text("address", Address), "Opens an address, or searches for words. With the name of a search engine in front, uses that one. Without anything, opens the start page. A private tab is in a window of its own."),
    command("back", &[flag("tab", 't'), flag("background", 'b')], &[], Rest::None, "Goes back. With a count, by as many pages."),
    command("forward", &[flag("tab", 't'), flag("background", 'b')], &[], Rest::None, "Goes forward. With a count, by as many pages."),
    command("reload", &[flag("force", 'f')], &[], Rest::None, "Loads the page again. With --force, without using anything in the cache."),
    command("stop", &[], &[], Rest::None, "Stops loading."),
    command("home", &WHERE, &[], Rest::None, "Opens the start page."),
    command("up", &WHERE, &[], Rest::None, "Goes up in the path of the address. With a count, by as many levels."),
    command("increment", &WHERE, &[maybe("by", Nothing)], Rest::None, "Adds to the last number in the address. The default is 1, or the count."),
    command("decrement", &WHERE, &[maybe("by", Nothing)], Rest::None, "Subtracts from the last number in the address."),
    command("save", &[value("format", "html|complete|mhtml")], &[], maybe_text("file", File), "Saves the page. Asks for a name if there is none."),
    command("print", &[], &[], maybe_text("file", File), "Writes the page to a PDF file. Without a name, gives it to print.command."),
    command("download", &[], &[], maybe_text("address", Address), "Downloads an address, or the page itself."),
    command("view-source", &[], &[], Rest::None, "Shows the source of the page."),
    command("inspect", &[], &[], Rest::None, "Opens the developer tools of the engine in a new tab."),
    command("zoom", &[flag("keep", 'k')], &[maybe("change", OneOf(&["in", "out", "reset", "50", "75", "100", "125", "150", "200"]))], Rest::None, "Changes the size of the page, in percent, or back to the usual one. With --keep, also in the future for this site. Uses the count if there is nothing else."),
    command("find", &[flag("backward", 'b')], &[], maybe_text("text", Nothing), "Searches for a text in the page. Without a text, removes the marks. Large letters only count if there are any in the text."),
    command("find-next", &[], &[], Rest::None, "Goes to the next place where the text was found."),
    command("find-previous", &[], &[], Rest::None, "Goes to the previous place where the text was found."),
    command("scroll", &[], &[needed("where", OneOf(SCROLL))], Rest::None, "Scrolls. A number means pixels downwards, or a position if it ends in %. With a count, so many times, or to this percentage for top and bottom."),
    command("js", &[flag("page", 'p'), flag("frames", 'f'), flag("show", 's')], &[], Rest::Raw { name: "code", optional: false }, "Runs JavaScript, apart from the scripts of the page. With --page, among them. With --frames, in all frames. With --show, shows the result."),
    // Tabs and windows.
    command("tab-close", &[], &[maybe("number", Tab)], Rest::None, "Closes this tab, or the one with a number. With a count, the one with that number."),
    command("tab-next", &[], &[], Rest::None, "Goes to the next tab, or by as many as the count."),
    command("tab-previous", &[], &[], Rest::None, "Goes to the previous tab, or by as many as the count."),
    command("tab-select", &[], &[], maybe_text("number", Tab), "Goes to a tab: a number, -1 for the last one, \"last\" for the one used before, or words from its title or address. Uses the count if there is nothing else."),
    command("tab-move", &[], &[maybe("position", Nothing)], Rest::None, "Moves the tab to a position, or by +1 or -1."),
    command("tab-clone", &WHERE, &[], Rest::None, "Opens the same page again."),
    command("tab-only", &[flag("left", 'l'), flag("right", 'r')], &[], Rest::None, "Closes all other tabs of the window. With --left or --right, only those on that side."),
    command("tab-reopen", &[], &[], Rest::None, "Opens the tab again that was closed last."),
    command("tab-detach", &[], &[], Rest::None, "Moves the tab to a window of its own."),
    command("tab-mute", &[], &[], Rest::None, "Switches the sound of the tab off or on."),
    command("window-close", &[], &[], Rest::None, "Closes the window with all its tabs."),
    command("fullscreen", &[], &[], Rest::None, "Shows only the page, on the whole screen, or ends this."),
    command("quit", &[flag("save", ' ')], &[], Rest::None, "Ends the browser. With --save, the next start opens the same tabs, without those of private windows."),
    // Without a mouse.
    command("hint", &[flag("rapid", 'r')], &[maybe("group", Group)], Rest::Line { name: "action", optional: true }, "Shows labels to choose something on the page. Groups are the settings hint.<group>. Actions are follow, tab, background, window, private, yank, hover, focus, download, prompt, or a command that contains {link}. With --rapid, goes on after each choice."),
    command("insert", &[], &[], Rest::None, "Changes to the mode in which keys go to the page."),
    command("mode", &[], &[needed("mode", Mode)], Rest::None, "Changes to a mode: normal, insert, pass."),
    command("prompt", &[], &[], maybe_text("command", Nothing), "Opens the line for commands with this text in it. Ends the text with a space to go on typing."),
    command("press", &[], &[needed("keys", Nothing)], Rest::None, "Sends keys to the page."),
    command("keys", &[], &[needed("keys", Nothing)], Rest::None, "Does what these keys would do if they were typed."),
    command("focus-input", &[], &[], Rest::None, "Puts the cursor into the first text field of the page. With a count, into that one."),
    command("edit-text", &[], &[], Rest::None, "Opens the text field with the cursor in the editor."),
    command("escape", &[], &[], Rest::None, "Ends whatever is going on: typing, hints, marks of a search, full screen."),
    // In the prompt.
    command("accept", &[], &[], Rest::None, "In the prompt: runs the command, or gives the answer."),
    command("complete", &[], &[needed("direction", OneOf(&["next", "previous", "page-down", "page-up"]))], Rest::None, "In the prompt: chooses one of the proposals."),
    command("recall", &[], &[needed("direction", OneOf(&["older", "newer"]))], Rest::None, "In the prompt: brings back what was typed before."),
    // Text.
    command("yank", &[flag("primary", 'p')], &[], maybe_text("what", OneOf(YANK)), "Copies the address (default), title, host, selection or a link for Markdown, or any other text. With --primary, for the middle mouse button."),
    command("text", &[], &[needed("action", OneOf(TEXT))], Rest::None, "Copies, cuts, pastes and so on, in the page."),
    // Forms.
    command("fill", &[], &[], Rest::None, "Asks form.query for the contents of the form on this page, and fills it."),
    command("store", &[flag("update", 'u'), value("info", "text")], &[], Rest::None, "Gives the contents of the form to form.store. With --update, as a new version of what was filled before. With --info, with a description."),
    // Sites.
    command("site", &[flag("keep", 'k'), flag("everywhere", 'e'), flag("host", ' ')], &[needed("switch", Switch), maybe("value", Value)], Rest::None, "Changes what this site may do: until the browser ends, or for good with --keep. Values are those of the switch, or \"toggle\" and \"default\". With --everywhere, for all sites. With --host, only for the exact host."),
    command("rule", &[flag("keep", 'k')], &[], text("rule", Nothing), "Adds a rule, as in uBlock Origin: source, destination, type, action. The action \"remove\" removes it."),
    command("trust", &[flag("keep", 'k')], &[], Rest::None, "Switches all filtering off for this site, or on again."),
    command("keep-changes", &[], &[], Rest::None, "Makes all temporary changes of sites permanent."),
    command("forget-changes", &[], &[], Rest::None, "Takes all temporary changes of sites back."),
    command("edit", &[], &[needed("what", OneOf(EDIT))], Rest::None, "Opens the configuration, rules, own filters or bookmarks in the editor."),
    command("lists-update", &[flag("force", 'f')], &[], Rest::None, "Updates the filter lists that are old enough, or all of them."),
    command("list", &[], &[needed("name", Nothing), needed("state", OneOf(&["on", "off", "default"]))], Rest::None, "Switches a filter list on or off. browser:lists shows them."),
    command("clear-data", &[], &[needed("what", OneOf(CLEAR))], Rest::None, "Deletes what this site has stored, or all sites, or the cache, or the visited pages."),
    command("import", &[flag("replace", ' ')], &[], text("file", File), "Imports a file made by this browser, by the phone, or by tools/ubo_import.py."),
    command("export", &[], &[], text("file", File), "Writes all rules, lists and bookmarks to a file."),
    // Bookmarks.
    command("bookmark-add", &[value("folder", "path"), value("url", "address")], &[], maybe_text("title", Nothing), "Adds the page to the bookmarks. Folders are separated by /."),
    command("bookmark-remove", &[], &[], maybe_text("address", Bookmark), "Removes the page, or an address, from the bookmarks."),
    // Synchronisation.
    command("sync", &[], &[], Rest::None, "Synchronises now, as set in sync.*."),
    command("sync-connect", &[], &[], Rest::None, "Connects with other devices. Asks for the password that encrypts the data."),
    command("sync-disconnect", &[], &[], Rest::None, "Forgets the key for the synchronised data. The data stay where they are."),
    command("sync-share", &[], &[needed("group", Nothing), needed("with", OneOf(&["all", "kind", "none"]))], Rest::None, "Chooses what is shared with which devices. browser:sync shows the groups."),
    // Configuration.
    command("set", &[SAVE], &[needed("setting", Setting)], maybe_text("value", Value), "Changes a setting. Without a value, shows it. With --save, also in the configuration file."),
    command("toggle", &[SAVE], &[needed("setting", Setting)], Rest::None, "Switches a setting on or off."),
    command("cycle", &[SAVE], &[needed("setting", Setting)], text("values", Nothing), "Changes a setting to the next one of several values."),
    command("reset", &[SAVE], &[needed("setting", Setting)], Rest::None, "Gives a setting its default value."),
    command("bind", &[value("mode", "mode"), SAVE], &[needed("keys", Nothing)], Rest::Line { name: "command", optional: false }, "Binds keys to a command, or several."),
    command("unbind", &[value("mode", "mode"), SAVE, flag("all", ' ')], &[maybe("keys", Nothing)], Rest::None, "Removes a binding. With --all, all of them, or all of the mode."),
    command("alias", &[SAVE], &[needed("name", Nothing)], Rest::Line { name: "command", optional: false }, "Gives a name to a command or its beginning."),
    command("bar", &[value("tabs", "number"), flag("none", ' ')], &[maybe("edge", OneOf(&["top", "bottom"]))], Rest::Raw { name: "elements", optional: true }, "Adds a bar to all windows. The first one in the configuration replaces the default ones. With --tabs, it is only shown with so many tabs. See browser:bars."),
    command("source", &[], &[], text("file", File), "Runs the commands in another file."),
    command("config-reload", &[], &[], Rest::None, "Reads the configuration file again."),
    // Programs.
    command("spawn", &[flag("shell", 's'), flag("message", 'm'), flag("commands", 'c')], &[], Rest::Raw { name: "program", optional: false }, "Runs a program. With --shell, in a shell. With --message, shows what it writes. With --commands, runs what it writes as commands. {url} and the like are arguments, and in a shell variables such as $BROWSER_URL."),
    command("repeat", &[], &[needed("times", Nothing)], Rest::Line { name: "command", optional: false }, "Runs a command several times."),
    command("again", &[], &[], Rest::None, "Runs the last command again that was bound to keys."),
    command("later", &[], &[needed("seconds", Nothing)], Rest::Line { name: "command", optional: false }, "Runs a command after a time."),
    command("message", &[flag("error", 'e')], &[], text("text", Nothing), "Shows a text."),
    command("get", &[], &[], text("text", Nothing), "Prints a text with {…} replaced, for calls from a shell."),
    command("help", &[], &[maybe("command", Command)], Rest::None, "Explains a command, or lists all of them."),
    command("download-cancel", &[], &[maybe("number", Nothing)], Rest::None, "Cancels the last download that is still running, or the one with a number."),
    command("download-open", &[], &[], maybe_text("program", Nothing), "Opens the last finished download with a program."),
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
            assert!(d.help.ends_with('.') && !d.summary().is_empty(), "{}", d.name);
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
