//! Filter lists as text: the catalogue of known lists, and uBlock Origin's preprocessor directives
//! (`!#if`, `!#else`, `!#endif`, `!#include`).

use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// uBlock Origin's own catalogue, as shipped with its releases.
pub const BUILTIN_CATALOGUE: &str = include_str!("../resources/ubo-assets.json");

/// Lists with this prefix are written by uBO's maintainers. Only these may use scriptlets that can
/// do harm in the wrong hands, such as setting arbitrary cookies.
const TRUSTED_PREFIX: &str = "ublock-";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ListInfo {
    /// uBO's ID, or the URL for lists added by the user.
    pub id: String,
    pub title: String,
    /// `default`, `ads`, `privacy`, `malware`, `annoyances`, `multipurpose`, `regions`, `custom`.
    pub group: String,
    /// Subgroup within the group, or empty.
    pub parent: String,
    /// Where to get it: the main location first, then mirrors.
    pub urls: Vec<String>,
    pub default_on: bool,
    /// Languages a regional list is made for.
    pub languages: Vec<String>,
    pub support: String,
}

impl ListInfo {
    pub fn is_trusted(&self) -> bool {
        self.id.starts_with(TRUSTED_PREFIX)
    }

    /// A list the user added by its URL.
    pub fn custom(url: &str) -> Self {
        Self {
            id: url.into(),
            title: url.into(),
            group: "custom".into(),
            parent: String::new(),
            urls: vec![url.into()],
            default_on: false,
            languages: Vec::new(),
            support: String::new(),
        }
    }
}

/// Reads uBO's `assets.json`. Entries this version cannot use are skipped. The order is kept.
pub fn parse_catalogue(json: &str) -> Result<Vec<ListInfo>, String> {
    let all: Map<String, Value> = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let strings = |v: &Value| -> Vec<String> {
        match v {
            Value::String(s) => vec![s.clone()],
            Value::Array(a) => a.iter().filter_map(|s| Some(s.as_str()?.to_string())).collect(),
            _ => Vec::new(),
        }
    };
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let lists: Vec<ListInfo> = all
        .iter()
        .filter(|(id, v)| v["content"] == "filters" && !id.contains("://"))
        .filter_map(|(id, v)| {
            let mut urls = strings(&v["contentURL"]);
            urls.extend(strings(&v["cdnURLs"]));
            // Everything else is a path inside the extension.
            urls.retain(|u| u.starts_with("https://"));
            let mut seen = HashSet::new();
            urls.retain(|u| seen.insert(u.clone()));
            (!urls.is_empty()).then(|| ListInfo {
                id: id.clone(),
                title: v["title"].as_str().unwrap_or(id).to_string(),
                group: text(&v["group"]),
                parent: v["parent"].as_str().unwrap_or("").replace('|', " › "),
                urls,
                default_on: v["off"] != true,
                languages: text(&v["lang"]).split_whitespace().map(String::from).collect(),
                support: text(&v["supportURL"]),
            })
        })
        .collect();
    if lists.is_empty() {
        return Err("no filter lists in the catalogue".into());
    }
    Ok(lists)
}

/// Properties of this browser that lists can ask for in `!#if`. Chosen to be what uBO would report
/// in Chromium on a phone, minus capabilities we do not have.
const ENVIRONMENT: &[&str] = &["ext_ublock", "env_chromium", "env_mobile", "adguard_ext_chromium", "adguard_ext_opera"];
const KNOWN_FALSE: &[&str] = &[
    "ext_ubol", "ext_devbuild", "env_brave", "env_edge", "env_firefox", "env_legacy", "env_mv3", "env_safari",
    "cap_html_filtering", "cap_ipaddress", "false", "ext_abp", "adguard", "adguard_app_android",
    "adguard_app_cli", "adguard_app_ios", "adguard_app_mac", "adguard_app_windows", "adguard_ext_android_cb",
    "adguard_ext_chromium_mv3", "adguard_ext_edge", "adguard_ext_firefox", "adguard_ext_safari",
];

fn evaluate_token(token: &str) -> Option<bool> {
    let (negated, name) = match token.strip_prefix('!') {
        Some(name) => (true, name),
        None => (false, token),
    };
    let value = if ENVIRONMENT.contains(&name) {
        true
    } else if KNOWN_FALSE.contains(&name) || name.starts_with("cap_") {
        false
    } else {
        return None;
    };
    Some(value != negated)
}

/// Evaluates the condition of an `!#if`, strictly from left to right like uBO. `None` if it is not
/// understood, in which case the content is kept.
fn evaluate(expression: &str) -> Option<bool> {
    let expression = expression.trim();
    let expression = expression
        .strip_prefix('(')
        .and_then(|e| e.strip_suffix(')'))
        .unwrap_or(expression);
    let mut words = expression.split_whitespace();
    let mut result = evaluate_token(words.next()?)?;
    while let Some(operator) = words.next() {
        let next = evaluate_token(words.next()?)?;
        match operator {
            "||" => result = result || next,
            "&&" => result = result && next,
            _ => return None,
        }
    }
    Some(result)
}

/// Removes the parts of a list that `!#if` excludes.
pub fn prune(text: &str) -> String {
    // For each open `!#if`: whether its current branch is dropped, `None` if not understood.
    let mut stack: Vec<Option<bool>> = Vec::new();
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        if let Some(directive) = line.strip_prefix("!#") {
            let word = directive.split(|c: char| !c.is_ascii_alphabetic()).next().unwrap_or("");
            match word {
                "if" => {
                    stack.push(evaluate(&directive[2..]).map(|keep| !keep));
                    continue;
                }
                "else" => {
                    if let Some(top) = stack.last_mut() {
                        *top = top.map(|dropped| !dropped);
                    }
                    continue;
                }
                "endif" => {
                    stack.pop();
                    continue;
                }
                _ => {}
            }
        }
        if !stack.contains(&Some(true)) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

static INCLUDE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^!#include +(\S+)").unwrap());

#[derive(Debug, PartialEq, Eq)]
pub enum Expanded {
    /// The complete text.
    Done(String),
    /// These files are needed first. Call again with them added.
    Missing(Vec<String>),
}

/// More included files than this are not a filter list any more.
const MAX_INCLUDES: usize = 200;

/// Applies `!#if` and `!#include` to a downloaded list. `files` maps URLs to downloaded texts and
/// must contain `main`. Only files below the directory of the including list can be included.
pub fn expand(main: &str, files: &HashMap<String, String>) -> Expanded {
    fn walk(url: &str, files: &HashMap<String, String>, seen: &mut HashSet<String>, missing: &mut Vec<String>, out: &mut String) {
        let Some(text) = files.get(url) else {
            missing.push(url.into());
            return;
        };
        let directory = url.split(['?', '#']).next().unwrap_or(url);
        let directory = &directory[..directory.rfind('/').map_or(0, |i| i + 1)];
        for line in prune(text).lines() {
            let target = INCLUDE.captures(line).map(|c| c.get(1).map_or("", |m| m.as_str()));
            match target {
                Some(t) if !t.contains("..") && !t.contains(':') && !t.starts_with(['/', '\\']) => {
                    let sub = format!("{directory}{t}");
                    if seen.len() < MAX_INCLUDES && seen.insert(sub.clone()) {
                        walk(&sub, files, seen, missing, out);
                    }
                }
                Some(_) => {}
                None => {
                    out.push_str(line);
                    out.push('\n');
                }
            }
        }
    }
    let (mut missing, mut out) = (Vec::new(), String::new());
    let mut seen = HashSet::from([main.to_string()]);
    walk(main, files, &mut seen, &mut missing, &mut out);
    if missing.is_empty() { Expanded::Done(out) } else { Expanded::Missing(missing) }
}

/// Header information of a list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Metadata {
    pub title: Option<String>,
    pub homepage: Option<String>,
    /// How long the list stays up to date, by its own account.
    pub expires_hours: Option<u32>,
}

static HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:!|#)\s*(title|homepage|expires)\s*:\s*(.+?)\s*$").unwrap());
static EXPIRES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(\d{1,4})\s*(d|h)?").unwrap());

pub fn metadata(text: &str) -> Metadata {
    let mut m = Metadata::default();
    for line in text.lines().take(40) {
        let Some(c) = HEADER.captures(line) else { continue };
        let value = c[2].to_string();
        match c[1].to_ascii_lowercase().as_str() {
            "title" => m.title = m.title.or(Some(value.chars().take(200).collect())),
            "homepage" => m.homepage = m.homepage.or(Some(value)),
            _ => {
                if let Some(e) = EXPIRES.captures(&value) {
                    let n: u32 = e[1].parse().unwrap_or(0);
                    let hours = if e.get(2).is_some_and(|u| u.as_str().eq_ignore_ascii_case("h")) { n } else { n * 24 };
                    m.expires_hours = Some(hours.clamp(4, 24 * 30));
                }
            }
        }
    }
    m
}

/// Rejects downloads that are obviously not a filter list, such as error pages and login forms.
pub fn is_plausible(text: &str) -> bool {
    let start = text.trim_start_matches('\u{feff}').trim_start();
    let lower: String = start.chars().take(200).collect::<String>().to_ascii_lowercase();
    !start.is_empty() && !lower.starts_with('<') && !lower.starts_with('{') && !text.contains('\0')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_has_the_defaults() {
        let lists = parse_catalogue(BUILTIN_CATALOGUE).unwrap();
        let on: Vec<&str> = lists.iter().filter(|l| l.default_on).map(|l| l.id.as_str()).collect();
        assert_eq!(on, [
            "ublock-filters", "ublock-badware", "ublock-privacy", "ublock-unbreak", "ublock-quick-fixes",
            "easylist", "easyprivacy", "urlhaus-1", "plowe-0",
        ]);
        assert!(lists.len() > 40);
        assert!(lists.iter().all(|l| l.urls.iter().all(|u| u.starts_with("https://"))));
        assert!(lists.iter().find(|l| l.id == "DEU-0").unwrap().languages.contains(&"de".to_string()));
        assert!(parse_catalogue("{}").is_err());
        assert!(!ListInfo::custom("https://ublock-evil.example/").is_trusted());
    }

    #[test]
    fn conditions() {
        for (expression, value) in [
            ("env_mobile", Some(true)),
            ("!env_mobile", Some(false)),
            ("env_firefox || env_chromium", Some(true)),
            ("env_firefox && env_mobile || env_chromium", Some(true)),
            ("(cap_html_filtering)", Some(false)),
            ("!cap_something_new", Some(true)),
            ("unknown_thing", None),
            ("env_mobile ||", None),
            ("", None),
        ] {
            assert_eq!(evaluate(expression), value, "{expression}");
        }
    }

    #[test]
    fn prunes() {
        let text = "a\n!#if env_firefox\nb\n!#if env_mobile\nc\n!#endif\n!#else\nd\n!#endif\n!#if strange\ne\n!#else\nf\n!#endif\ng";
        assert_eq!(prune(text), "a\nd\ne\nf\ng\n");
        assert_eq!(prune("!#endif\n!#else\na"), "a\n");
        assert_eq!(prune("!#if env_firefox\na"), "");
    }

    #[test]
    fn includes() {
        let main = "https://l.example/dir/main.txt";
        let mut files = HashMap::from([(
            main.to_string(),
            "a\n!#include sub.txt\n!#if env_firefox\n!#include not.txt\n!#endif\n!#include ../up.txt\n!#include https://evil.example/x\n!#include /abs\nb".to_string(),
        )]);
        assert_eq!(expand(main, &files), Expanded::Missing(vec!["https://l.example/dir/sub.txt".into()]));
        files.insert("https://l.example/dir/sub.txt".into(), "s\n!#include main.txt\n!#include sub.txt".into());
        assert_eq!(expand(main, &files), Expanded::Done("a\ns\nb\n".into()));
    }

    #[test]
    fn reads_metadata() {
        let m = metadata("[Adblock Plus 2.0]\n! Title: EasyList\n! Expires: 4 days (update frequency)\n! Homepage: https://easylist.to/");
        assert_eq!(m.title.as_deref(), Some("EasyList"));
        assert_eq!(m.expires_hours, Some(96));
        assert_eq!(metadata("! Expires: 12 hours").expires_hours, Some(12));
        assert_eq!(metadata("||a^").expires_hours, None);
    }

    #[test]
    fn plausibility() {
        assert!(is_plausible("! list\n||a^"));
        for bad in ["", " \n", "<!DOCTYPE html>", "  <html>", "{\"error\":1}", "a\0b"] {
            assert!(!is_plausible(bad), "{bad:?}");
        }
    }
}
