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

/// A text from elsewhere, for where it is not in quotes.
fn harmless(text: &str) -> String {
    let text = text.replace(char::is_control, " ");
    let mut text = text.trim();
    // As when pasted into the address bar of others: whoever wants to run a script types it.
    while is_script(text) {
        text = text[11..].trim_start();
    }
    if !text.contains(char::is_whitespace)
        && let Some(address) = address(text)
    {
        return address;
    }
    let mut result = String::new();
    for c in text.trim_matches(';').chars() {
        // No `;;`, and no `{name}`.
        if c == ';' && result.ends_with(';') {
            continue;
        }
        result.push(c);
        if c == '{' {
            result.push(' ');
        }
    }
    result
}

/// Whether a name of a file can be in a command as it is.
pub fn is_harmless(text: &str) -> bool {
    !text.contains(char::is_control) && separator(text).is_none() && !text.match_indices('{').any(|(i, _)| variable(&text[i..]).is_some())
}

/// Replaces variables in a text that will be read as commands once more, so that every value is
/// only ever a value there.
fn insert(text: &str, variables: Variables) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        result += &rest[..at];
        rest = &rest[at..];
        let Some((name, value)) = variable(rest).and_then(|name| Some((name, variables(name)?))) else {
            result.push('{');
            rest = &rest[1..];
            continue;
        };
        rest = &rest[name.len() + 2..];
        let command = result.rfind(";; ").map_or(&result[..], |i| &result[i + 3..]).trim_start();
        let (name, before) = command.split_once(char::is_whitespace).unwrap_or((command, ""));
        let given = words(before).unwrap_or_default();
        let arguments = given.iter().filter(|w| !matches!(w.0.first(), Some(Part::Text(t)) if t.starts_with('-'))).count();
        result += &match commands::find(name) {
            Some(d) if matches!(d.rest, Rest::Text { .. }) && arguments >= d.arguments.len() => {
                let value = harmless(&value);
                // Not an option either.
                if value.starts_with('-') && arguments == d.arguments.len() { format!("-- {value}") } else { value }
            }
            Some(d) if d.name == "js" => serde_json::Value::from(value).to_string(),
            _ => quote(&value.replace(char::is_control, " ")),
        };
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
    pub fn expand(&self, variables: Variables, count: Option<u32>) -> Ready {
        let arguments: Vec<String> = self.arguments.iter().map(|w| w.expand(variables)).collect();
        let is_later = matches!(self.definition.name, "set" | "cycle") && arguments.first().is_some_and(|name| crate::settings::is_template(name));
        let mut rest = match self.definition {
            d if d.name == "prompt" => insert(&self.rest, variables),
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
            options: self.options.iter().map(|(k, v)| (*k, v.expand(variables))).collect(),
            arguments,
            is_script: is_script(&self.rest),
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
            "option" => Some("--tab ;; quit".into()),
            "nested" => Some("{url}{{url}};;;".into()),
            "script" => Some(" JavaScript: javascript:alert(1)".into()),
            "link" => Some("https://a.example/?{url};;'#a".into()),
            "lines" => Some("a\n;; quit".into()),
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

    /// What `prompt` shows is read once more.
    #[test]
    fn values_are_harmless_in_the_prompt() {
        let typed = |line: &str| parse(line, &BTreeMap::new()).unwrap()[0].expand(&variables, None).rest.trim_end().to_string();
        for (line, shown, runs) in [
            ("prompt open {link}", "open https://a.example/?%7Burl%7D;;'#a", r#"open [] "https://a.example/?%7Burl%7D;;'#a""#),
            ("prompt open {title}", "open it's \"here\" ; quit", r#"open [] "it's \"here\" ; quit""#),
            ("prompt open {option}", "open -- --tab ; quit", r#"open [] "--tab ; quit""#),
            ("prompt open --tab {option}", "open --tab -- --tab ; quit", r#"open tab= [] "--tab ; quit""#),
            ("prompt open {nested}", "open { url}{ { url}}", r#"open [] "{ url}{ { url}}""#),
            ("prompt open {script}", "open alert(1)", r#"open [] "alert(1)""#),
            ("prompt open {lines}", "open a ; quit", r#"open [] "a ; quit""#),
            ("prompt set start-page {lines}", "set start-page a ; quit", r#"set ["start-page"] "a ; quit""#),
            ("prompt spawn a {title}", r#"spawn a "it's \"here\" ;; quit""#, r#"spawn [] "a \"it's \\\"here\\\" ;; quit\"""#),
            ("prompt js x({option})", r#"js x("--tab ;; quit")"#, r#"js [] "x(\"--tab ;; quit\")""#),
        ] {
            assert_eq!(typed(line), shown, "{line}");
            assert_eq!(read(&typed(line)), [runs], "{line}");
        }
        assert_eq!(split("a \"it's \\\"here\\\" ;; quit\""), ["a", "it's \"here\" ;; quit"]);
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
