//! Compares the manual with what the browser really has. So nothing can be added, changed or removed
//! without its explanation.

use crate::app::help;
use crate::bars::ELEMENTS;
use crate::settings::{self, Definition, Kind};
use crate::sites::{JAVASCRIPT, Switch};
use crate::{commands, config, language};
use browser_core::store::Store;
use browser_core::switches;
use browser_manual::{Block, Entry, PROGRAM, Page, find, pages, plain};
use std::collections::{BTreeMap, BTreeSet};

fn page(id: &str) -> &'static Page {
    find(id).unwrap()
}

/// The code in the first column of a table.
fn first_column(blocks: &[Block], begins: &str) -> BTreeSet<String> {
    let rows = blocks.iter().filter_map(|b| if let Block::Table(rows) = b { Some(rows) } else { None }).flatten();
    rows.map(|(a, _)| plain(a)).filter(|a| a.starts_with(begins)).collect()
}

fn names<'a>(all: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
    all.into_iter().map(str::to_string).collect()
}

fn one_of(all: &[&str], word: &str) -> String {
    let (last, others) = all.split_last().unwrap();
    format!("{} {word} {last}", others.join(", "))
}

/// The line that says what a setting accepts.
fn facts(d: &Definition) -> String {
    let what = match d.kind {
        Kind::Bool => "true or false".into(),
        Kind::Number { min, max } => format!("A number from {min} to {max}"),
        Kind::OneOf(all) => one_of(all, "or"),
        Kind::Colour => "A colour".into(),
        Kind::Text | Kind::Secret => "A text".into(),
        Kind::Pattern => "A regular expression".into(),
        Kind::Words if matches!(d.name, "engine.flags" | "form.fields") => "Words".into(),
        Kind::Words => "A program".into(),
    };
    let restart = if matches!(d.name, "languages" | "user-agent" | "engine.flags" | "pointer.theme" | "pointer.size" | "color-scheme") { " Takes effect at the next start." } else { "" };
    format!("{what}. Default: {}.{restart}", if d.default.is_empty() { "empty" } else { d.default })
}

#[test]
fn settings() {
    let page = page("settings");
    let mut wanted = BTreeSet::new();
    for d in settings::ALL.iter().chain(settings::FAMILIES) {
        let e = d.help().unwrap_or_else(|| panic!("{} is not in the manual", d.name));
        assert_eq!(e.paragraph(0).unwrap(), facts(d), "{}", d.name);
        assert!(e.summary(1).len() > 10, "{}: {}", d.name, e.summary(1));
        wanted.insert(e.name);
    }
    assert_eq!(page.entries().map(|e| e.name).collect::<BTreeSet<_>>(), wanted);
    // Those that exist from the beginning are there with their value.
    let text = |e: Entry| e.blocks.iter().map(|b| match b {
        Block::Paragraph(t) => plain(t),
        Block::List(all) => all.iter().map(|t| plain(t)).collect(),
        _ => String::new(),
    }).collect::<String>();
    for (name, value) in settings::MEMBERS {
        let text = text(settings::find(name).unwrap().help().unwrap());
        assert!(text.contains(name) && text.contains(value), "{name}");
    }
}

#[test]
fn commands() {
    let all: Vec<(&str, String)> = page("commands").entries().map(|e| (e.name, e.usage.to_string())).collect();
    for d in commands::ALL {
        let usage = all.iter().find(|(n, _)| *n == d.name).unwrap_or_else(|| panic!("{} is not in the manual", d.name));
        assert_eq!(usage.1, d.usage());
        assert!(d.summary().len() > 10 && d.summary().len() < 130, "{}: {}", d.name, d.summary());
        // Every option is explained, if it is not one of those that are explained together.
        let e = page("commands").entry(d.name).unwrap();
        let text = browser_manual::html(e.blocks);
        for o in d.options.iter().filter(|o| !matches!(o.name, "tab" | "background" | "window" | "private" | "here" | "save")) {
            assert!(text.contains(&format!("--{}", o.name)) || d.name == "save", "{} --{}", d.name, o.name);
        }
        // So is every word that it accepts.
        for a in d.arguments {
            if let commands::Hint::OneOf(words) = a.hint {
                for w in words.iter().filter(|w| !w.starts_with(|c: char| c.is_ascii_digit())) {
                    assert!(text.contains(&format!("<code>{w}</code>")), "{} {w}", d.name);
                }
            }
        }
    }
    assert_eq!(all.len(), commands::ALL.len());
    let hint = browser_manual::html(page("commands").entry("hint").unwrap().blocks);
    let yank = browser_manual::html(page("commands").entry("yank").unwrap().blocks);
    assert!(commands::HINT_ACTIONS.iter().all(|a| hint.contains(&format!("<code>{a}</code>"))));
    assert!(commands::YANK.iter().all(|a| yank.contains(&format!("<code>{a}</code>"))));
}

/// Switches that only others know what to do with.
const WITHOUT_EFFECT: [&str; 5] = ["container", "desktop-site", "no-csp-reports", "no-large-media", "protected-media"];

#[test]
fn switches_of_sites() {
    let page = page("sites");
    for d in switches::DEFINITIONS {
        let Some(e) = page.entry(d.name) else {
            assert!(WITHOUT_EFFECT.contains(&d.name) && browser_manual::html(page.section("Switches")).contains(&format!("<code>{}</code>", d.name)), "{}", d.name);
            continue;
        };
        let what = match d.kind {
            switches::Kind::Bool => "true or false".into(),
            switches::Kind::OneOf(all) => one_of(all, "or"),
            switches::Kind::Number { min, max } => format!("A number from {min} to {max}"),
            switches::Kind::Name => unreachable!("no such switch has an effect"),
        };
        // The values can be in any order.
        let sorted = |t: &str| t.split([' ', ',']).filter(|w| !w.is_empty() && *w != "or").map(str::to_string).collect::<BTreeSet<_>>();
        let facts = e.paragraph(0).unwrap();
        let (values, default) = facts.split_once(". Default: ").unwrap();
        assert_eq!((sorted(values), default), (sorted(&what), format!("{}.", d.builtin).as_str()), "{}", d.name);
        assert!(!e.summary(1).is_empty() && !WITHOUT_EFFECT.contains(&d.name));
    }
    let javascript = page.entry("javascript").unwrap();
    assert_eq!(javascript.paragraph(0).unwrap(), format!("{}. Default: {}.", one_of(&JAVASCRIPT, "or"), Switch::Javascript.value(&Store::new("device"), "a.example")));
    assert_eq!(page.entries().count(), switches::DEFINITIONS.len() - WITHOUT_EFFECT.len() + 1);
}

#[test]
fn bars_and_values() {
    let (formats, values): (BTreeSet<String>, _) = first_column(page("config").section("Values"), "{").into_iter().partition(|v| v.contains(':'));
    for example in &formats {
        assert_ne!(&crate::language::expand(example, &|_| Some("7".into())), example);
    }
    assert!(formats.contains("{title:.20}") && crate::language::expand("{index:0>3}", &|_| Some("7".into())) == "007");
    let elements: BTreeSet<String> = ELEMENTS.iter().filter(|e| !matches!(**e, "tabs" | "space" | "text" | "button")).map(|e| format!("{{{e}}}")).collect();
    let others: BTreeSet<String> = ["scheme", "path", "origin", "site", "count", "selection", "clipboard", "primary", "config", "link"].map(|n| format!("{{{n}}}")).into();
    assert_eq!(values, elements.union(&others).cloned().collect());
    // No others are in the code.
    let code = include_str!("app/show.rs").split_once("fn tab_value").unwrap().1.split_once("fn version").unwrap().0;
    for line in code.lines().filter_map(|l| l.trim().strip_prefix('"')).filter(|l| l.contains("\" =>")) {
        let name = line.split('"').next().unwrap();
        assert!(values.contains(&format!("{{{name}}}")) || matches!(name, "block" | "allow"), "{name}");
    }
    let bars = page("config").section("Bars");
    let special = names(["tabs", "url", "space", "text", "button"]);
    assert!(special.iter().all(|n| first_column(bars, "").contains(n)));
    for key in first_column(bars, "").difference(&special) {
        let value = match key.as_str() {
            "Element" | "Setting" => continue,
            "foreground" | "background" => "#123",
            "align" => "left",
            "bold" => "true",
            "width" | "min" | "max" | "padding" => "1",
            _ => "stop",
        };
        assert!(crate::bars::parse("top", None, &format!("text({key}={value})")).is_ok(), "{key}");
    }
    let programs = first_column(page("config").section("Programs"), "BROWSER_");
    assert_eq!(programs, crate::app::VARIABLES.iter().map(|v| format!("BROWSER_{}", v.to_uppercase())).collect());
}

#[test]
fn defaults() {
    let [_, Block::Code(_, text)] = page("config").section("Defaults") else { panic!("not in the manual") };
    assert_eq!(text, include_str!("default.conf"));
}

/// What the manual shows has to work.
#[test]
fn examples() {
    let directory = std::env::temp_dir().join(format!("browser-manual-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("colours"), "").unwrap();
    let path = directory.join("config");
    let mut count = BTreeMap::new();
    for p in pages() {
        for b in &p.blocks {
            let Block::Code(kind, text) = b else { continue };
            *count.entry(kind.as_str()).or_insert(0) += 1;
            match kind.as_str() {
                "conf" => {
                    std::fs::write(&path, text).unwrap();
                    let (_, mistakes) = config::Config::load(&path, false);
                    assert!(mistakes.is_empty(), "{}: {mistakes:?}", p.title());
                }
                "rules" => Store::new("test").set_rules_text(text, 0).unwrap(),
                "" => text.lines().for_each(|l| {
                    language::parse(l, &BTreeMap::new()).unwrap_or_else(|e| panic!("{}: {l}: {e}", p.title()));
                }),
                // Checked by hand.
                "sh" | "json" | "text" | "filters" | "css" => {}
                other => panic!("{}: {other}", p.title()),
            }
        }
    }
    std::fs::remove_dir_all(&directory).unwrap();
    assert!(count["conf"] > 10 && count["rules"] > 2 && count[""] > 3, "{count:?}");
}

#[test]
fn command_line() {
    let usage = crate::usage();
    let usage = usage.lines().filter_map(|l| l.trim().split(' ').next()).filter(|w| w.starts_with("--"));
    let wanted: BTreeSet<&str> = usage.chain(["--"]).collect();
    let options = page("browser").section("Options");
    assert_eq!(options.iter().filter_map(|b| if let Block::Entry(n, _) = b { Some(n.as_str()) } else { None }).collect::<BTreeSet<_>>(), wanted);
}

#[test]
fn topics() {
    for (about, url) in [
        ("", Some("browser:help")),
        ("open", Some("browser:commands#open")),
        ("font", Some("browser:settings#font")),
        ("search.w", Some("browser:settings#search.%3Cname%3E")),
        ("cookies", Some("browser:manual/sites#cookies")),
        ("sync", Some("browser:commands#sync")),
        (&format!("{PROGRAM}-sync"), Some("browser:manual/sync")),
        ("config", Some("browser:manual/config")),
        (PROGRAM, Some("browser:manual/browser")),
        ("settings", Some("browser:manual/settings")),
        ("nonsense", None),
    ] {
        assert_eq!(help(about).as_deref(), url, "{about}");
    }
}
