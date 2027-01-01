//! The language of the configuration file, of keys, buttons, the prompt and external calls.
//!
//! A line is a list of commands, separated by ` ;; `. A command is a list of words. What a command
//! accepts is described in [`crate::commands`], and only that decides how its words are read: some
//! commands take the rest of their text as it is.

use crate::commands::{self, Definition, Rest};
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

    pub fn expand(&self, variables: Variables) -> String {
        let part = |p: &Part| match p {
            Part::Text(t) => t.clone(),
            Part::Variable(name) => variables(name).unwrap_or_else(|| format!("{{{name}}}")),
        };
        self.0.iter().map(part).collect()
    }
}

/// The name in a text that begins with `{name}`.
fn variable(text: &str) -> Option<&str> {
    let name = &text[1..text.find('}')?];
    let valid = name.starts_with(|c: char| c.is_ascii_lowercase()) && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.'));
    valid.then_some(name)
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

/// Takes one word off the beginning of a text.
fn word(text: &mut &str) -> Result<Option<Word>, String> {
    *text = text.trim_start();
    if text.is_empty() {
        return Ok(None);
    }
    let mut word = Word::default();
    let mut quote = None;
    loop {
        let Some(c) = text.chars().next() else {
            return match quote {
                Some(q) => Err(format!("a closing {q} is missing")),
                None => Ok(Some(word)),
            };
        };
        let rest = &text[c.len_utf8()..];
        match (c, quote) {
            (c, None) if c.is_whitespace() => return Ok(Some(word)),
            (c, Some(q)) if c == q => quote = None,
            ('\'' | '"', None) => {
                quote = Some(c);
                // Two quotes make an empty word.
                if word.0.is_empty() {
                    word.0.push(Part::Text(String::new()));
                }
            }
            ('\\', None | Some('"')) => {
                let next = rest.chars().next().ok_or("nothing follows the backslash")?;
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
    if !text.is_empty() && text.chars().all(plain) && text != ";;" {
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
    pub fn expand(&self, variables: Variables, count: Option<u32>) -> Ready {
        let arguments: Vec<String> = self.arguments.iter().map(|w| w.expand(variables)).collect();
        let is_later = matches!(self.definition.name, "set" | "cycle") && arguments.first().is_some_and(|name| crate::settings::is_template(name));
        let mut rest = if self.definition.rest.expands() && !is_later { expand(&self.rest, variables) } else { self.rest.clone() };
        // `prompt open` is there to go on typing, so the space is not left to chance. After a value,
        // there is nothing to add.
        if self.definition.name == "prompt" && !self.rest.is_empty() && !self.rest.ends_with('}') {
            rest.push(' ');
        }
        Ready {
            name: self.definition.name,
            options: self.options.iter().map(|(k, v)| (*k, v.expand(variables))).collect(),
            arguments,
            rest,
            count,
        }
    }
}

/// Where a text that is taken as it is ends.
fn separator(text: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(at) = text[from..].find(";;").map(|i| i + from) {
        let before = text[..at].chars().next_back().is_none_or(char::is_whitespace);
        let after = text[at + 2..].chars().next().is_none_or(char::is_whitespace);
        if before && after {
            return Some(at);
        }
        from = at + 2;
    }
    None
}

/// Reads a line. `aliases` are texts that replace the first word of a command.
pub fn parse(line: &str, aliases: &BTreeMap<String, String>) -> Result<Vec<Call>, String> {
    let mut calls = Vec::new();
    let mut text = line.trim().to_string();
    let mut depth = 0;
    loop {
        let mut rest = text.as_str();
        let Some(first) = word(&mut rest)? else { break };
        let name = first.expand(&|_| None);
        if name == ";;" {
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
        calls.push(call);
        text = after;
    }
    Ok(calls)
}

fn arguments(definition: &'static Definition, text: &str) -> Result<(Call, String), String> {
    let mut call = Call { definition, options: BTreeMap::new(), arguments: Vec::new(), rest: String::new() };
    let mut text = text;
    let mut options_end = false;
    loop {
        text = text.trim_start();
        let is_option = !options_end && text.starts_with('-') && text.len() > 1 && !text[1..].starts_with(|c: char| c.is_ascii_digit() || c.is_whitespace());
        // From here on, the rest is not read word by word.
        if !is_option && call.arguments.len() == definition.arguments.len() && !matches!(definition.rest, Rest::None) {
            let end = match definition.rest {
                Rest::Line { .. } | Rest::Raw { .. } => text.len(),
                _ => separator(text).unwrap_or(text.len()),
            };
            call.rest = text[..end].trim_end().into();
            text = text[end..].strip_prefix(";;").unwrap_or("");
            break;
        }
        let mut after = text;
        let Some(w) = word(&mut after)? else { break };
        let shown = w.expand(&|_| None);
        if text.starts_with(";;") && shown == ";;" {
            text = after;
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
        let option = definition
            .options
            .iter()
            .find(|o| name.strip_prefix("--") == Some(o.name) || (o.short != ' ' && name == format!("-{}", o.short)))
            .ok_or_else(|| format!("unknown option {name}"))?;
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
            _ => None,
        }
    }

    fn split(text: &str) -> Vec<String> {
        words(text).unwrap().iter().map(|w| w.expand(&variables)).collect()
    }

    /// Commands as name, options, arguments and rest.
    fn read(line: &str) -> Vec<String> {
        let show = |c: Call| {
            let r = c.expand(&variables, None);
            let options: String = r.options.iter().map(|(k, v)| format!(" {k}={v}")).collect();
            format!("{}{options} {:?} {:?}", r.name, r.arguments, r.rest)
        };
        parse(line, &BTreeMap::new()).unwrap().into_iter().map(show).collect()
    }

    fn error(line: &str) -> String {
        parse(line, &BTreeMap::new()).unwrap_err()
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
        assert_eq!(read("message {title}"), ["message [] \"it's \\\"here\\\" ;; quit\""]);
    }

    #[test]
    fn quoting() {
        for text in ["a", "a b", "", "it's", "say \"it's\"", "{url}", "a\\b", ";;", "it's {url}"] {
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
        assert!(read("").is_empty());
        assert_eq!(read("prompt open"), ["prompt [] \"open \""]);
        assert_eq!(read("prompt open {url}"), ["prompt [] \"open https://a.example/?q=x y\""]);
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
        let names = |line| parse(line, &all).map(|c| c.iter().map(|c| c.expand(&|_| None, None)).map(|r| format!("{} {}", r.name, r.rest)).collect::<Vec<_>>());
        assert_eq!(names("n a b").unwrap(), ["open a b"]);
        assert_eq!(names("bye").unwrap(), ["tab-close ", "open https://x.example"]);
        assert!(names("l").is_err());
    }
}
