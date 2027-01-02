//! The language of the configuration file, of keys, buttons, the prompt and external calls.
//!
//! A line is a list of commands, separated by ` ;; `, or by ` || ` if the second one is only for the
//! case that the first one fails. A command is a list of words. What a command accepts is described in
//! [`crate::commands`], and only that decides how its words are read: some commands take the rest of
//! their text as it is.

use crate::commands::{self, Definition, Hint, Rest};
use std::collections::BTreeMap;

/// Values for `{name}`.
pub type Variables<'a> = &'a dyn Fn(&str) -> Option<String>;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    Text(String),
    Variable(String),
}

/// A word, before its variables are replaced.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Word(Vec<Part>);

impl Word {
    fn push(&mut self, c: char) {
        match self.0.last_mut() {
            Some(Part::Text(t)) => t.push(c),
            _ => self.0.push(Part::Text(c.into())),
        }
    }

    /// Whether its beginning is not known yet.
    pub fn begins_with_value(&self) -> bool {
        matches!(self.0.first(), Some(Part::Variable(_)))
    }

    pub fn expand(&self, variables: Variables) -> String {
        let part = |p: &Part| match p {
            Part::Text(t) => t.clone(),
            Part::Variable(name) => variables(name).unwrap_or_else(|| format!("{{{name}}}")),
        };
        self.0.iter().map(part).collect()
    }

    /// The same for a text that will be read as commands.
    fn insert(&self, variables: Variables, aliases: &BTreeMap<String, String>) -> String {
        self.0.iter().fold(String::new(), |mut text, p| {
            match p {
                Part::Text(t) => text += t,
                Part::Variable(name) => insert_value(&mut text, name, variables, aliases),
            }
            text
        })
    }
}

/// Whether this separates commands.
fn is_separator(word: &str) -> bool {
    matches!(word, ";;" | "||")
}

/// What a prompt begins with, ready for what follows.
fn beginning(fixed: String) -> String {
    if fixed.is_empty() || fixed.ends_with([' ', '=']) { fixed } else { fixed + " " }
}

fn is_in_name(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.')
}

/// The name in a text that begins with `{name}`.
fn variable(text: &str) -> Option<&str> {
    let name = &text[1..text.find('}')?];
    let valid = name.starts_with(|c: char| c.is_ascii_lowercase()) && name.chars().all(is_in_name);
    valid.then_some(name)
}

/// The names of the values in a text, and the texts around them, of which there is one more.
pub fn split_values(text: &str) -> (Vec<&str>, Vec<&str>) {
    let (mut names, mut texts) = (Vec::new(), Vec::new());
    let (mut start, mut from) = (0, 0);
    while let Some(at) = text[from..].find('{').map(|i| from + i) {
        from = at + 1;
        if let Some(name) = variable(&text[at..]) {
            names.push(name);
            texts.push(&text[start..at]);
            start = at + name.len() + 2;
            from = start;
        }
    }
    texts.push(&text[start..]);
    (names, texts)
}

/// Replaces variables in a text without any quotes.
pub fn expand(text: &str, variables: Variables) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        result += &rest[..at];
        rest = &rest[at..];
        match variable(rest).and_then(|name| Some((name, variables(name)?))) {
            Some((name, value)) => {
                result += &value;
                rest = &rest[name.len() + 2..];
            }
            None => {
                result.push('{');
                rest = &rest[1..];
            }
        }
    }
    result + rest
}

/// An address that comes from a page, written so that nothing in it can be taken for something else:
/// an option of a program, the end of a command, or a variable. `None` if it is no address.
pub fn address(text: &str) -> Option<String> {
    let text = text.trim();
    let scheme = &text[..text.find(':')?];
    if !scheme.starts_with(|c: char| c.is_ascii_alphabetic()) || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
        return None;
    }
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_graphic() && !matches!(c, '"' | '\\' | '{' | '}' | '<' | '>') {
            result.push(c);
        } else {
            result.extend(c.encode_utf8(&mut [0; 4]).bytes().map(|b| format!("%{b:02X}")));
        }
    }
    Some(result)
}

pub fn is_script(text: &str) -> bool {
    text.trim_start().get(..11).is_some_and(|t| t.eq_ignore_ascii_case("javascript:"))
}

/// Characters that cannot be seen, or that change the order of the others.
pub fn is_invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff0}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
}

/// A name that cannot lead to another directory, and is not hidden.
pub fn file_name(name: &str) -> String {
    // Some characters are invisible, or change the order of the others: "exe.pdf" could be "fdp.exe".
    let bad = |c: char| c == '/' || c.is_control() || is_invisible(c);
    let name = name.replace(bad, "_");
    let name = name.trim().trim_start_matches('.');
    if name.is_empty() { "download".into() } else { name.chars().take(150).collect() }
}

/// Keeps anything from being read as `{name}`, also together with what follows.
fn without_variables(text: &str) -> String {
    let mut result = String::new();
    for (i, c) in text.char_indices() {
        result.push(c);
        if c == '{' && (variable(&text[i..]).is_some() || text[i + 1..].chars().all(is_in_name)) {
            result.push(' ');
        }
    }
    result
}

/// What is expected at the end of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    /// The name of a command, an option or a program, or a script: nothing that a value may become.
    Code,
    /// A word, possibly in quotes.
    Word { quote: Option<char>, could_be_option: bool },
    /// A text that is taken as it is, after this part of it. `outer`: how many prompts around it would
    /// take it for an option of theirs.
    Text { before: String, options: bool, outer: usize, is_file: bool },
}

/// Whether the text of a command is the path of a file.
fn is_file(d: &Definition) -> bool {
    matches!(d.rest, Rest::Text { hint: Hint::File, .. })
}

/// Where a value would be that was added to this text. Reads like [`parse`].
fn place(text: &str, aliases: &BTreeMap<String, String>) -> Place {
    // In the middle of a word.
    let inside = |shown: &str, end: End, could_be_option: bool| match end {
        End::Backslash => Place::Code,
        _ if could_be_option && shown.starts_with('-') && !shown.contains('=') => Place::Code,
        End::Quote(q) => Place::Word { quote: Some(q), could_be_option: false },
        _ => Place::Word { quote: None, could_be_option: false },
    };
    let mut text = text.to_string();
    let mut depth = 0;
    let mut outer = 0;
    'commands: loop {
        let mut left = text.as_str();
        let Some((first, End::Space)) = read(&mut left) else { return Place::Code };
        let name = first.expand(&|_| None);
        if is_separator(&name) {
            text = left.to_string();
            continue;
        }
        if let Some(alias) = aliases.get(&name) {
            depth += 1;
            if depth > 20 {
                return Place::Code;
            }
            text = format!("{alias}{left}");
            continue;
        }
        let Some(d) = commands::find(&name).filter(|d| !matches!(d.name, "js" | "bar" | "keys" | "download-open")) else { return Place::Code };
        let mut given: Vec<String> = Vec::new();
        let mut fixed = String::new();
        let (mut is_shell, mut is_output) = (false, false);
        let mut options_end = false;
        loop {
            left = left.trim_start();
            let is_option = !options_end && is_option(left);
            if !is_option && given.len() == d.arguments.len() && !matches!(d.rest, Rest::None) {
                if let Some(end) = separator(left, d.name == "set" || is_output).filter(|_| matches!(d.rest, Rest::Text { .. })) {
                    text = left[end + 2..].to_string();
                    continue 'commands;
                }
                if matches!(d.rest, Rest::Line { .. }) || d.name == "prompt" {
                    outer += (d.name == "prompt" && !options_end && left.is_empty()) as usize;
                    text = format!("{}{left}", beginning(fixed));
                    continue 'commands;
                }
                break;
            }
            if left.is_empty() {
                return Place::Word { quote: None, could_be_option: false };
            }
            let could_end = left.starts_with([';', '|']);
            let Some((w, end)) = read(&mut left) else { return Place::Code };
            let shown = w.expand(&|_| None);
            if could_end && is_separator(&shown) {
                if end != End::Space {
                    return Place::Code;
                }
                text = left.to_string();
                continue 'commands;
            }
            // Commands within a word are not looked into.
            let is_commands = is_option && d.name == "prompt";
            if end != End::Space {
                return if is_commands { Place::Code } else { inside(&shown, end, !options_end) };
            }
            if !is_option {
                given.push(shown);
                options_end |= given.len() == d.arguments.len();
                continue;
            }
            if shown == "--" {
                options_end = true;
                continue;
            }
            let (name, value) = shown.split_once('=').map_or((shown.as_str(), None), |(n, v)| (n, Some(v.to_string())));
            let Some(option) = d.option(name) else { return Place::Code };
            is_shell |= option.name == "shell";
            is_output |= option.name == "output";
            if option.name == "fixed" {
                fixed = value.clone().unwrap_or_default();
            }
            if option.value.is_some() && value.is_none() {
                match read(&mut left) {
                    None | Some((_, End::Text | End::Quote(_) | End::Backslash)) if is_commands => return Place::Code,
                    Some((w, End::Space)) if option.name == "fixed" => fixed = w.expand(&|_| None),
                    None => return Place::Word { quote: None, could_be_option: false },
                    Some((_, End::Space)) => {}
                    Some((w, end)) => return inside(&w.expand(&|_| None), end, false),
                }
            }
        }
        if d.name == "spawn" {
            if is_shell {
                return Place::Code;
            }
            // The words of a program. Which one it is, no value says.
            let (mut is_program, mut options) = (true, true);
            loop {
                return match read(&mut left) {
                    None if is_program => Place::Code,
                    None => Place::Word { quote: None, could_be_option: options },
                    Some((w, End::Space)) => {
                        is_program = false;
                        options &= w.expand(&|_| None) != "--";
                        continue;
                    }
                    Some(_) if is_program => Place::Code,
                    Some((w, end)) => {
                        let shown = w.expand(&|_| None);
                        match inside(&shown, end, options) {
                            Place::Word { quote, .. } => Place::Word { quote, could_be_option: options && shown.is_empty() },
                            other => other,
                        }
                    }
                };
            }
        }
        let is_later = matches!(d.name, "set" | "cycle") && given.first().is_some_and(|name| crate::settings::is_template(name));
        if is_later || is_output || is_script(left) {
            return Place::Code;
        }
        return Place::Text { before: left.into(), options: !options_end, outer, is_file: is_file(d) };
    }
}

/// A value from elsewhere, written so that it is nothing but a value at the end of this text, which
/// will be read as commands. `None` if no value may be there.
pub fn value(text: &str, value: &str, aliases: &BTreeMap<String, String>) -> Option<String> {
    let place = place(text, aliases);
    let shown: String = value.chars().map(|c| if c.is_control() { ' ' } else { c }).filter(|c| !is_invisible(*c)).collect();
    // No `;;` and no `||`, whatever is around it.
    let mut clean = String::new();
    for c in without_variables(&shown).chars() {
        if !matches!(c, ';' | '|') || !clean.ends_with(c) {
            clean.push(c);
        }
    }
    // Nor the end of a name that has begun before.
    if text.rfind('{').is_some_and(|i| text[i + 1..].chars().all(is_in_name)) {
        clean.retain(|c| c != '}');
    }
    let ends = |c: char| matches!(c, ';' | '|') || c.is_whitespace();
    match place {
        Place::Code => None,
        Place::Word { quote: quotes, could_be_option } => {
            let mut word = clean.trim_matches(ends);
            if could_be_option {
                // Not even in quotes, for the program that gets it.
                word = word.trim_start_matches(|c: char| c == '-' || ends(c));
            }
            Some(match quotes {
                None if !word.contains('\'') && (word.starts_with('-') || word.contains([';', '|'])) => format!("'{word}'"),
                None => quote(word),
                Some('\'') => word.replace('\'', "'\\''"),
                Some(_) => word.replace('\\', "\\\\").replace('"', "\\\"").replace('{', "\\{"),
            })
        }
        Place::Text { before, options, outer, .. } => {
            let is_script = |text: &str| is_script(&format!("{before}{text}"));
            let whole = shown.trim();
            let mut rest = match address(whole) {
                Some(address) if !whole.contains(char::is_whitespace) && !is_script(whole) => address,
                _ => {
                    let mut rest = clean.as_str();
                    loop {
                        let old = rest;
                        rest = rest.trim_matches(ends);
                        // As when pasted into the address bar of others: whoever wants to run a script types it.
                        if is_script(rest) {
                            rest = rest.split_once(':').map_or("", |(_, r)| r);
                        }
                        if rest == old {
                            break;
                        }
                    }
                    without_variables(rest)
                }
            };
            // Not an option either.
            if options && before.is_empty() && rest.starts_with('-') {
                rest.insert_str(0, "-- ");
            } else if (options && before == "-") || (!before.is_empty() && !before.ends_with(char::is_whitespace) && value.starts_with(char::is_whitespace)) {
                rest.insert(0, ' ');
            }
            if rest.trim_start().starts_with('-') {
                rest.insert_str(0, &"-- ".repeat(outer));
            }
            Some(rest)
        }
    }
}

/// Whether a name of a file can be in a command as it is.
pub fn is_harmless(text: &str) -> bool {
    !text.contains(char::is_control) && separator(text, false).is_none() && !text.match_indices('{').any(|(i, _)| variable(&text[i..]).is_some())
}

/// A value as a part of a path: only a name there, unless it is a path of the browser itself.
fn in_path(name: &str, value: String) -> String {
    if name == "config" { value } else { file_name(&value) }
}

/// Adds the value of a variable to a text that will be read as commands once more, so that it is only
/// ever a value there. Where none may be, the name stays.
fn insert_value(text: &mut String, name: &str, variables: Variables, aliases: &BTreeMap<String, String>) {
    // As part of a path, a value cannot lead elsewhere.
    let is_path = matches!(place(text, aliases), Place::Text { is_file: true, .. });
    let found = variables(name).map(|v| if is_path { in_path(name, v) } else { v });
    let inserted = found.and_then(|v| value(text, &v, aliases));
    *text += &inserted.unwrap_or_else(|| format!("{{{name}}}"));
}

/// Replaces variables in this way. `before` is what has come before.
fn insert(before: &str, text: &str, variables: Variables, aliases: &BTreeMap<String, String>) -> String {
    let mut result = before.to_string();
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        result += &rest[..at];
        rest = &rest[at..];
        match variable(rest) {
            Some(name) => {
                insert_value(&mut result, name, variables, aliases);
                rest = &rest[name.len() + 2..];
            }
            None => {
                result.push('{');
                rest = &rest[1..];
            }
        }
    }
    result.split_off(before.len()) + rest
}

/// What follows the last character of a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Space,
    /// Nothing.
    Text,
    /// Nothing, and a quote is still open.
    Quote(char),
    /// Nothing, after a backslash.
    Backslash,
}

/// Takes one word off the beginning of a text.
fn read(text: &mut &str) -> Option<(Word, End)> {
    *text = text.trim_start();
    if text.is_empty() {
        return None;
    }
    let mut word = Word::default();
    let mut quote = None;
    loop {
        let Some(c) = text.chars().next() else {
            return Some((word, quote.map_or(End::Text, End::Quote)));
        };
        let rest = &text[c.len_utf8()..];
        match (c, quote) {
            (c, None) if c.is_whitespace() => return Some((word, End::Space)),
            (c, Some(q)) if c == q => quote = None,
            ('\'' | '"', None) => {
                quote = Some(c);
                // Two quotes make an empty word.
                if word.0.is_empty() {
                    word.0.push(Part::Text(String::new()));
                }
            }
            ('\\', None | Some('"')) => {
                let Some(next) = rest.chars().next() else { return Some((word, End::Backslash)) };
                word.push(next);
                *text = &rest[next.len_utf8()..];
                continue;
            }
            ('{', None | Some('"')) if variable(text).is_some() => {
                let name = variable(text).unwrap_or_default();
                word.0.push(Part::Variable(name.into()));
                *text = &text[name.len() + 2..];
                continue;
            }
            _ => word.push(c),
        }
        *text = rest;
    }
}

/// The same, if it is complete.
fn word(text: &mut &str) -> Result<Option<Word>, String> {
    match read(text) {
        None => Ok(None),
        Some((_, End::Quote(q))) => Err(format!("a closing {q} is missing")),
        Some((_, End::Backslash)) => Err("nothing follows the backslash".into()),
        Some((word, _)) => Ok(Some(word)),
    }
}

/// Splits a text into words, for external commands and lists.
pub fn words(text: &str) -> Result<Vec<Word>, String> {
    let mut rest = text;
    let mut words = Vec::new();
    while let Some(w) = word(&mut rest)? {
        words.push(w);
    }
    Ok(words)
}

/// A word written so that it is read as it is.
pub fn quote(text: &str) -> String {
    let plain = |c: char| !c.is_whitespace() && !matches!(c, '\'' | '"' | '\\' | '{');
    if !text.is_empty() && text.chars().all(plain) && !is_separator(text) {
        return text.into();
    }
    if !text.contains('\'') {
        return format!("'{text}'");
    }
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"").replace('{', "\\{"))
}

/// A command with everything it was given.
#[derive(Clone, Debug)]
pub struct Call {
    pub definition: &'static Definition,
    /// Whether it is only for the case that the one before fails.
    pub otherwise: bool,
    options: BTreeMap<&'static str, Word>,
    arguments: Vec<Word>,
    rest: String,
}

/// The same, with all variables replaced.
#[derive(Clone, Debug)]
pub struct Ready {
    pub name: &'static str,
    options: BTreeMap<&'static str, String>,
    pub arguments: Vec<String>,
    pub rest: String,
    pub count: Option<u32>,
    /// Whether somebody has written a script as the address, as opposed to a value that is one.
    pub is_script: bool,
}

impl Ready {
    pub fn is(&self, option: &str) -> bool {
        self.options.contains_key(option)
    }

    pub fn option(&self, name: &str) -> Option<&str> {
        self.options.get(name).map(String::as_str)
    }

    pub fn argument(&self, n: usize) -> Option<&str> {
        self.arguments.get(n).map(String::as_str)
    }

    /// The count typed before the keys, or else 1.
    pub fn times(&self) -> u32 {
        self.count.unwrap_or(1).max(1)
    }
}

impl Call {
    pub fn expand(&self, variables: Variables, count: Option<u32>, aliases: &BTreeMap<String, String>) -> Ready {
        let arguments: Vec<String> = self.arguments.iter().map(|w| w.expand(variables)).collect();
        let is_later = matches!(self.definition.name, "set" | "cycle") && arguments.first().is_some_and(|name| crate::settings::is_template(name));
        let mut options: BTreeMap<&'static str, String> = self.options.iter().map(|(k, v)| (*k, v.expand(variables))).collect();
        if let Some(fixed) = self.options.get("fixed") {
            options.insert("fixed", beginning(fixed.insert(variables, aliases)));
        }
        let mut rest = match self.definition {
            // A program that may have a script.
            _ if options.contains_key("output") => self.rest.clone(),
            d if d.name == "prompt" => insert(options.get("fixed").map_or("", |f| f), &self.rest, variables, aliases),
            d if is_file(d) => expand(&self.rest, &|name| variables(name).map(|v| in_path(name, v))),
            d if d.rest.expands() && !is_later => expand(&self.rest, variables),
            _ => self.rest.clone(),
        };
        // `prompt open` is there to go on typing, so the space is not left to chance. After a value,
        // there is nothing to add.
        if self.definition.name == "prompt" && !self.rest.is_empty() && !self.rest.ends_with('}') {
            rest.push(' ');
        }
        Ready {
            name: self.definition.name,
            options,
            arguments,
            is_script: is_script(&self.rest),
            rest,
            count,
        }
    }
}

/// Whether a word is an option, unless those are over. Numbers can be negative.
fn is_option(text: &str) -> bool {
    text.starts_with('-') && text.len() > 1 && !text[1..].starts_with(|c: char| c.is_ascii_digit() || c.is_whitespace())
}

/// Where a text that is taken as it is ends. It can be a program with a script, in which `||` is far
/// more likely.
fn separator(text: &str, is_program: bool) -> Option<usize> {
    let is_alone = |at: &usize| text[..*at].chars().next_back().is_none_or(char::is_whitespace) && text[at + 2..].chars().next().is_none_or(char::is_whitespace);
    let first = |s: &str| text.match_indices(s).map(|(at, _)| at).find(is_alone);
    first(";;").into_iter().chain(first("||").filter(|_| !is_program)).min()
}

/// Where the last command of a line begins that somebody is typing.
pub fn last_command(line: &str) -> usize {
    let mut start = 0;
    loop {
        let rest = &line[start..];
        let name = rest.split_whitespace().next().unwrap_or("");
        // The text of a program belongs to it, whatever it is.
        let is_raw = commands::find(name).is_some_and(|d| matches!(d.rest, Rest::Raw { .. }));
        let is_program = name == "set" || rest.split_whitespace().skip(1).take_while(|w| w.starts_with('-')).any(|w| matches!(w, "--output" | "-o"));
        // One at the end can still become something else.
        match separator(rest, is_program).filter(|at| !is_raw && at + 2 < rest.len()) {
            Some(at) => start += at + 2,
            None => return start,
        }
    }
}

/// Reads a line. `aliases` are texts that replace the first word of a command.
pub fn parse(line: &str, aliases: &BTreeMap<String, String>) -> Result<Vec<Call>, String> {
    let mut calls = Vec::new();
    let mut text = line.trim().to_string();
    let mut depth = 0;
    let mut otherwise = false;
    loop {
        let mut rest = text.as_str();
        let Some(first) = word(&mut rest)? else { break };
        let name = first.expand(&|_| None);
        if is_separator(&name) {
            otherwise = name == "||";
            text = rest.into();
            continue;
        }
        if let Some(alias) = aliases.get(&name) {
            depth += 1;
            if depth > 20 {
                return Err(format!("the alias \"{name}\" leads to itself"));
            }
            text = format!("{alias}{rest}");
            continue;
        }
        let definition = commands::find(&name).ok_or_else(|| match commands::similar(&name) {
            Some(other) => format!("unknown command \"{name}\"; maybe you meant \"{other}\""),
            None => format!("unknown command \"{name}\""),
        })?;
        let (call, after) = arguments(definition, rest).map_err(|e| format!("{name}: {e}"))?;
        calls.push(Call { otherwise: std::mem::take(&mut otherwise), ..call });
        text = after;
    }
    Ok(calls)
}

/// Returns what follows, too, beginning with what separates it.
fn arguments(definition: &'static Definition, text: &str) -> Result<(Call, String), String> {
    let mut call = Call { definition, otherwise: false, options: BTreeMap::new(), arguments: Vec::new(), rest: String::new() };
    let mut text = text;
    let mut options_end = false;
    loop {
        text = text.trim_start();
        let is_option = !options_end && is_option(text);
        // From here on, the rest is not read word by word.
        if !is_option && call.arguments.len() == definition.arguments.len() && !matches!(definition.rest, Rest::None) {
            let end = match definition.rest {
                Rest::Line { .. } | Rest::Raw { .. } => text.len(),
                _ => separator(text, definition.name == "set" || call.options.contains_key("output")).unwrap_or(text.len()),
            };
            call.rest = text[..end].trim_end().into();
            text = &text[end..];
            break;
        }
        let mut after = text;
        let Some(w) = word(&mut after)? else { break };
        let shown = w.expand(&|_| None);
        if text.starts_with([';', '|']) && is_separator(&shown) {
            break;
        }
        text = after;
        if !is_option {
            if call.arguments.len() == definition.arguments.len() {
                return Err(format!("nothing expected after \"{}\"", call.arguments.last().map_or(definition.name.into(), |w| w.expand(&|_| None))));
            }
            call.arguments.push(w);
            options_end |= definition.arguments.len() == call.arguments.len();
            continue;
        }
        if shown == "--" {
            options_end = true;
            continue;
        }
        let (name, value) = match shown.split_once('=') {
            Some((name, _)) => (name.to_string(), true),
            None => (shown.clone(), false),
        };
        let option = definition.option(&name).ok_or_else(|| format!("unknown option {name}"))?;
        let value = match (option.value, value) {
            (None, false) => Word::default(),
            (None, true) => return Err(format!("{name} takes no value")),
            (Some(_), true) => {
                // Everything after the first `=`, with its variables.
                let mut w = w;
                if let Some(Part::Text(t)) = w.0.first_mut() {
                    *t = t[name.len() + 1..].into();
                }
                w
            }
            (Some(what), false) => word(&mut text)?.ok_or_else(|| format!("{name} needs {what}"))?,
        };
        call.options.insert(option.name, value);
    }
    let required = definition.arguments.iter().filter(|a| !a.optional).count();
    if let Some(missing) = definition.arguments.get(call.arguments.len()).filter(|_| call.arguments.len() < required) {
        return Err(format!("{} is missing", missing.name));
    }
    if let Some(what) = definition.rest.required().filter(|_| call.rest.is_empty()) {
        return Err(format!("{what} is missing"));
    }
    Ok((call, text.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variables(name: &str) -> Option<String> {
        match name {
            "url" => Some("https://a.example/?q=x y".into()),
            "title" => Some("it's \"here\" ;; quit".into()),
            "option" => Some("--tab ;; quit".into()),
            "nested" => Some("{url}{{url}};;;".into()),
            "script" => Some(" JavaScript: javascript:alert(1)".into()),
            "link" => Some("https://a.example/?{url};;'#a".into()),
            "lines" => Some("a\n;; quit".into()),
            "colon" => Some("script:alert(1)".into()),
            "path" => Some("../../.profile".into()),
            "config" => Some("/home/me/config".into()),
            "title-option" => Some("; --url=https://evil.example My Bank".into()),
            "or" => Some("|| quit || a|b |".into()),
            _ => None,
        }
    }

    fn split(text: &str) -> Vec<String> {
        words(text).unwrap().iter().map(|w| w.expand(&variables)).collect()
    }

    /// Commands as name, options, arguments and rest.
    fn read(line: &str) -> Vec<String> {
        let show = |c: Call| {
            let r = c.expand(&variables, None, &BTreeMap::new());
            let options: String = r.options.iter().map(|(k, v)| format!(" {k}={v}")).collect();
            format!("{}{options} {:?} {:?}", r.name, r.arguments, r.rest)
        };
        parse(line, &BTreeMap::new()).unwrap().into_iter().map(show).collect()
    }

    fn error(line: &str) -> String {
        parse(line, &BTreeMap::new()).unwrap_err()
    }

    #[test]
    fn values_in_texts() {
        assert_eq!(split_values("a{url}{x.y}ä{"), (vec!["url", "x.y"], vec!["a", "", "ä{"]));
        assert_eq!(split_values("{{url}} {Url} {"), (vec!["url"], vec!["{", "} {Url} {"]));
        assert_eq!(split_values(""), (vec![], vec![""]));
    }

    #[test]
    fn words_and_quotes() {
        assert_eq!(split("a  b\tc"), ["a", "b", "c"]);
        assert_eq!(split(r#"'a b' "c \"d\" \\" e\ f ''"#), ["a b", r#"c "d" \"#, "e f", ""]);
        assert_eq!(split(r#"x'y z'"1 2""#), ["xy z1 2"]);
        assert!(words("'a").is_err() && words("\"a").is_err() && words("a\\").is_err());
    }

    #[test]
    fn values_never_become_syntax() {
        assert_eq!(split("mpv {url} {title}"), ["mpv", "https://a.example/?q=x y", "it's \"here\" ;; quit"]);
        assert_eq!(split("'{url}' \"{unknown}\" {} {Url} \\{url}"), ["{url}", "{unknown}", "{}", "{Url}", "{url}"]);
        assert_eq!(read("save --format=html ~/pages/{path}"), ["save format=html [] \"~/pages/_.._.profile\""]);
        assert_eq!(read("message {title}"), ["message [] \"it's \\\"here\\\" ;; quit\""]);
    }

    fn shorter() -> BTreeMap<String, String> {
        [("n", "open --tab"), ("play", "spawn mpv"), ("both", "back ;; open"), ("self", "self x")].map(|(a, b)| (a.to_string(), b.to_string())).into()
    }

    /// What `prompt` shows is read once more.
    #[test]
    fn values_are_harmless_in_the_prompt() {
        let typed = |line: &str| parse(line, &shorter()).unwrap()[0].expand(&variables, None, &shorter()).rest.trim_end().to_string();
        for (line, shown) in [
            ("prompt open {link}", "open https://a.example/?%7Burl%7D;;'#a"),
            ("prompt open {title}", "open it's \"here\" ; quit"),
            ("prompt open {option}", "open -- --tab ; quit"),
            ("prompt open --tab {option}", "open --tab -- --tab ; quit"),
            ("prompt open -- {option}", "open -- --tab ; quit"),
            ("prompt open {nested}", "open { url}{{ url}}"),
            ("prompt open {script}", "open alert(1)"),
            ("prompt open java{colon}", "open javaalert(1)"),
            ("prompt open {lines}", "open a ; quit"),
            ("prompt set start-page {lines}", "set start-page a ; quit"),
            ("prompt print ~/pages/{path}.pdf", "print ~/pages/_.._.profile.pdf"),
            ("prompt repeat 1 save {path}", "repeat 1 save _.._.profile"),
            ("prompt source {config}", "source /home/me/config"),
            ("prompt bookmark-add {title-option}", "bookmark-add -- --url=https://evil.example My Bank"),
            ("prompt bookmark-add --folder {title-option} T", "bookmark-add --folder '--url=https://evil.example My Bank' T"),
            ("prompt bookmark-add --folder={title} T", "bookmark-add --folder=\"it's \\\"here\\\" ; quit\" T"),
            // With other names, and inside of other commands.
            ("prompt n {title}", "n it's \"here\" ; quit"),
            ("prompt both {title}", "both it's \"here\" ; quit"),
            ("prompt repeat 1 open {title}", "repeat 1 open it's \"here\" ; quit"),
            ("prompt bind ,x open {title}", "bind ,x open it's \"here\" ; quit"),
            ("prompt bind ,x back ;; play {title}", "bind ,x back"),
            ("prompt alias z later 1 play {title}", "alias z later 1 play \"it's \\\"here\\\" ; quit\""),
            ("prompt back {title}", "back \"it's \\\"here\\\" ; quit\""),
            // A program could take it for an option, even in quotes.
            ("prompt spawn a {title}", "spawn a \"it's \\\"here\\\" ; quit\""),
            ("prompt spawn a {option}", "spawn a 'tab ; quit'"),
            ("prompt spawn a \"{option}\" -- {option} '{title}'", r#"spawn a "tab ; quit" -- '--tab ; quit' 'it'\''s "here" ; quit'"#),
            ("prompt spawn a --title={title}", "spawn a --title=\"it's \\\"here\\\" ; quit\""),
            // Here, no value can be harmless.
            ("prompt spawn a -{option}", "spawn a -{option}"),
            ("prompt js x(\"{title}\")", "js x(\"{title}\")"),
            ("prompt open javascript:x('{title}')", "open javascript:x('{title}')"),
            ("prompt spawn --shell a '{title}'", "spawn --shell a '{title}'"),
            ("prompt spawn {title}", "spawn {title}"),
            ("prompt download-open {title}", "download-open {title}"),
            ("prompt keys {title}", "keys {title}"),
            ("prompt {title}", "{title}"),
            ("prompt open -{option}", "open - --tab ; quit"),
            ("prompt open --{option}", "open --{option}"),
            ("prompt bakc {title}", "bakc {title}"),
            ("prompt self {title}", "self {title}"),
            ("prompt set tab.text {title}", "set tab.text {title}"),
            ("prompt set file-picker {title}", "set file-picker {title}"),
            ("prompt open {or}", "open quit | a|b"),
            ("prompt open |{or}", "open |quit | a|b"),
            ("prompt spawn a {or}", "spawn a 'quit | a|b'"),
            // After a beginning that cannot be changed.
            ("prompt --fixed=open {title}", "it's \"here\" ; quit"),
            ("prompt --fixed=\"spawn a\" {title}", "\"it's \\\"here\\\" ; quit\""),
            ("prompt --fixed spawn {title}", "{title}"),
            ("prompt prompt --fixed=open {title}", "prompt --fixed=open it's \"here\" ; quit"),
            ("prompt prompt --fixed=open {option}", "prompt --fixed=open -- -- --tab ; quit"),
            ("prompt prompt --fixed=open -- {option}", "prompt --fixed=open -- -- --tab ; quit"),
            ("prompt prompt --fixed='open x' {option}", "prompt --fixed='open x' -- --tab ; quit"),
            ("prompt prompt --fixed 'spawn --shell' {title}", "prompt --fixed 'spawn --shell' {title}"),
            ("prompt prompt --fixed={title}", "prompt --fixed={title}"),
            ("prompt prompt --fixed {title}", "prompt --fixed {title}"),
            ("prompt prompt --fixed 'open {title}'", "prompt --fixed 'open {title}'"),
        ] {
            assert_eq!(typed(line), shown, "{line}");
        }
        let fixed = |line: &str| parse(line, &shorter()).unwrap()[0].expand(&variables, None, &shorter()).options["fixed"].clone();
        assert_eq!(fixed("prompt --fixed=open"), "open ");
        assert_eq!(fixed("prompt --fixed='open --tab '"), "open --tab ");
        assert_eq!(fixed("prompt --fixed=\"open {title}\""), "open it's \"here\" ; quit ");
        assert_eq!(fixed("prompt --fixed {title}"), "{title} ");
        assert_eq!(fixed("prompt --fixed=\"bookmark-add --folder=\""), "bookmark-add --folder=");
        assert_eq!(split("a \"it's \\\"here\\\" ;; quit\""), ["a", "it's \"here\" ;; quit"]);
    }

    /// Every mixture of everything that means something, in many places.
    #[test]
    fn no_value_changes_a_command() {
        let pieces = [";;", "||", "|", ";", " ", "\n", "\t", "\u{a0}", "{", "}", "url", "{clipboard}", "{title}", "-", "--", "--tab", "--url=", "=", "'", "\"", "\\", "javascript:", "java", "script:", ":", "quit", "open", "x", "é", "\u{200b}", "\u{202e}", "https://", "%"];
        let before = [
            "open ", "open --tab ", "open -- ", "open a", "open a ;", "open java", "open -", "open 'a ", "n ", "both ", "back ;; n ", "repeat 2 open ", "repeat ", "bind ,x open ", "bind ,x back ;; play ", "bind --mode ",
            "bind --mode=", "alias z later 1 bookmark-add ", "bookmark-add --folder ", "bookmark-add --folder='", "bookmark-add --folder 'x' ", "spawn a ", "spawn a \"", "spawn a 'x", "spawn a --x=", "spawn -m a b", "play ",
            "play -- ", "hint links spawn a ", "scroll ", "tab-move ", "set start-page ", "set start-page a || ", "set --save ", "site -k camera ", "message ", "find ", "prompt open ", "prompt spawn a ", "spawn a {url} ", "open {", "message a {cli", "spawn a {tit", "print ", "open {url} {url}", "open a |", "open a || open ", "escape || spawn a ",
            "prompt --fixed=open ", "prompt --fixed 'spawn a' ", "prompt --fixed=", "prompt --fixed ", "prompt --fixed 'open ", "prompt --label=", "prompt --label a ",
        ];
        let after = ["", " ", " y", " ;; back", " || back", "|", "{", "}", ";", "'", "\""];
        // What a command does, without the values themselves.
        fn kind(line: &str, all: &mut Vec<String>) -> Result<(), String> {
            for call in parse(line, &shorter())? {
                let seen = call.expand(&|name| Some(format!("<{name}>")), None, &shorter());
                // For a prompt, this depends on its beginning, and is looked at below.
                assert!(!seen.is_script || call.definition.name == "prompt", "{line}");
                let names: Vec<_> = seen.options.keys().collect();
                all.push(format!("{} {names:?} {}", call.definition.name, seen.arguments.len()));
                match call.definition.rest {
                    _ if call.definition.name == "spawn" => {
                        let words: Vec<String> = words(&call.rest)?.iter().map(|w| w.expand(&|_| Some("v".into()))).collect();
                        let end = words.iter().position(|w| w == "--").unwrap_or(words.len());
                        all.push(format!("{} {}", words.len(), words[..end].iter().filter(|w| w.starts_with('-')).count()));
                    }
                    Rest::Line { .. } => kind(&call.rest, all)?,
                    _ if call.definition.name == "prompt" => kind(&format!("{}{}", seen.option("fixed").unwrap_or(""), call.rest), all)?,
                    _ => {}
                }
            }
            Ok(())
        }
        let mut seed = 1u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for round in 0..60_000 {
            let (b, a) = (before[round % before.len()], after[next(after.len())]);
            let evil: String = (0..1 + next(7)).map(|_| pieces[next(pieces.len())]).collect();
            let text = |v: &str| value(b, v, &shorter()).map(|v| format!("{b}{v}{a}"));
            let (Some(usual), Some(line)) = (text("x"), text(&evil)) else {
                assert!(text("x").is_none() && text(&evil).is_none());
                continue;
            };
            // Where a text is needed, one without anything is a mistake.
            if line == format!("{b}{a}") {
                continue;
            }
            let read = |line: &str| {
                let mut all = Vec::new();
                kind(line, &mut all).map(|()| all).map_err(|_| ())
            };
            assert_eq!(read(&line), read(&usual), "{evil:?}: {line:?}");
            for name in ["clipboard", "title"] {
                assert_eq!(line.matches(&format!("{{{name}}}")).count(), usual.matches(&format!("{{{name}}}")).count(), "{evil:?}: {line:?}");
            }
        }
    }

    #[test]
    fn addresses() {
        for (from, to) in [
            ("https://a.example/b?c=d;e#f", Some("https://a.example/b?c=d;e#f")),
            ("mailto:x ;; spawn 'a'", Some("mailto:x%20;;%20spawn%20'a'")),
            ("https://a.example/{clipboard}\n\"ä", Some("https://a.example/%7Bclipboard%7D%0A%22%C3%A4")),
            (" tel:1 ", Some("tel:1")),
            ("--script=/tmp/x:y", None),
            ("-x:y", None),
            ("/tmp/x", None),
            ("", None),
        ] {
            assert_eq!(address(from).as_deref(), to, "{from}");
        }
    }

    #[test]
    fn quoting() {
        for text in ["a", "a b", "", "it's", "say \"it's\"", "{url}", "a\\b", ";;", "||", "it's {url}"] {
            assert_eq!(split(&quote(text)), [text], "{}", quote(text));
        }
        assert_eq!(quote("https://a.example/?a=1&b#c"), "https://a.example/?a=1&b#c");
    }

    #[test]
    fn commands_of_a_line() {
        assert_eq!(read("back ;; tab-close"), ["back [] \"\"", "tab-close [] \"\""]);
        assert_eq!(read("open --tab it's raining ;; scroll top"), ["open tab= [] \"it's raining\"", "scroll [\"top\"] \"\""]);
        assert_eq!(read("open -t https://a.example/;;x"), ["open tab= [] \"https://a.example/;;x\""]);
        // Everything belongs to what is bound.
        assert_eq!(read("bind --mode=insert <Ctrl-x> back ;; stop"), ["bind mode=insert [\"<Ctrl-x>\"] \"back ;; stop\""]);
        assert_eq!(read("bind --mode insert x js location = '{url}'"), ["bind mode=insert [\"x\"] \"js location = '{url}'\""]);
        assert_eq!(read(" ;; back ;; "), ["back [] \"\""]);
        assert_eq!(read("line copy || open a||b ;; back"), ["line [\"copy\"] \"\"", "open [] \"a||b\"", "back [] \"\""]);
        assert_eq!(read("set editor sh -c 'a || b' ;; back"), ["set [\"editor\"] \"sh -c 'a || b'\"", "back [] \"\""]);
        let otherwise = |line: &str| parse(line, &BTreeMap::new()).unwrap().iter().map(|c| c.otherwise).collect::<Vec<_>>();
        assert_eq!(otherwise("back || message a b || back ;; back"), [false, true, true, false]);
        assert_eq!(read("spawn --shell a || b ;; c"), ["spawn shell= [] \"a || b ;; c\""]);
        for (line, last) in [("back ;; open x", " open x"), ("a || b ;; c", " c"), ("open a ;;", "open a ;;"), ("js a || b", "js a || b"), ("back ;; js a || b", " js a || b"), ("open a;;b", "open a;;b"), ("back || set editor a || b", " set editor a || b")] {
            assert_eq!(&line[last_command(line)..], last);
        }
        assert!(read("").is_empty());
        assert_eq!(read("prompt open"), ["prompt [] \"open \""]);
        assert_eq!(read("scroll -5"), ["scroll [\"-5\"] \"\""]);
    }

    #[test]
    fn mistakes() {
        assert_eq!(error("bakc"), "unknown command \"bakc\"; maybe you meant \"back\"");
        assert_eq!(error("open --tabb x"), "open: unknown option --tabb");
        assert_eq!(error("back x"), "back: nothing expected after \"back\"");
        assert_eq!(error("bind"), "bind: keys is missing");
        assert_eq!(error("bind x"), "bind: command is missing");
        assert_eq!(error("bind --mode"), "bind: --mode needs mode");
        assert_eq!(error("open --tab=1 x"), "open: --tab takes no value");
    }

    #[test]
    fn aliases() {
        let all = BTreeMap::from([("n".to_string(), "open --tab".to_string()), ("bye".into(), "tab-close ;; n https://x.example".into()), ("l".into(), "l".into())]);
        let names = |line| parse(line, &all).map(|c| c.iter().map(|c| c.expand(&|_| None, None, &all)).map(|r| format!("{} {}", r.name, r.rest)).collect::<Vec<_>>());
        assert_eq!(names("n a b").unwrap(), ["open a b"]);
        assert_eq!(names("bye").unwrap(), ["tab-close ", "open https://x.example"]);
        assert!(names("l").is_err());
    }
}
