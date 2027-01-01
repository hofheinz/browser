//! Shows and changes the bookmarks of the browser, which are a text file (docs/FORMAT.md, section
//! 6). If the browser is running, it notices the change and synchronises it.

use browser_core::bookmark_text::{Entry, Outline, keep_comments, parse_path, write_path};
use browser_core::bookmarks;
use browser_core::files;
use browser_core::store::Store;
use browser_manual::PROGRAM;
use serde_json::{Value, json};
use std::fs;
use std::io::{ErrorKind, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Below the line that says how to call it.
const HELP: &str = "
  list [--json] [FOLDER]                   show bookmarks, one per line: address, title
  find [--json] WORD…                      only those that contain all of the words
  folders                                  show the folders
  add [--folder=F] [--first] ADDRESS [TITLE…]
  remove [--folder=F] ADDRESS…             ADDRESS can also be a title, or the beginning of either,
  change [--folder=F] [--url=ADDRESS] [--title=TITLE] [--to=F] ADDRESS    if only one fits
  add-folder FOLDER…
  remove-folder [--all] FOLDER…            --all: even if something is in it
  rename-folder FOLDER NEW                 also moves it: rename-folder News Old/News
  sort [FOLDER]                            by title
  import [--folder=F] [FILE]               from another browser (HTML), as JSON, or as text
  export [--format=html|json|text] [FILE]
  check                                    look for mistakes
  edit                                     open the file in $EDITOR
  path                                     show where the file is

Folders are written as News/Science. Without FILE, standard input and output are used.
The file is $BROWSER_BOOKMARKS, or bookmarks in the directory of the configuration.";

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match run(&arguments) {
        Ok(text) => match std::io::stdout().write_all(text.as_bytes()) {
            Err(e) if e.kind() != ErrorKind::BrokenPipe => ExitCode::FAILURE,
            _ => ExitCode::SUCCESS,
        },
        Err(e) => {
            eprintln!("{PROGRAM}-bookmarks: {e}");
            ExitCode::FAILURE
        }
    }
}

fn standard_file() -> Result<PathBuf, String> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(file) = set("BROWSER_BOOKMARKS") {
        return Ok(file);
    }
    let directory = set("XDG_CONFIG_HOME").or_else(|| set("HOME").map(|h| h.join(".config"))).ok_or("$HOME is not set")?;
    Ok(directory.join(PROGRAM).join("bookmarks"))
}

/// Options in the form `--name=value` or `--name`, and everything else.
struct Arguments<'a> {
    options: Vec<(&'a str, Option<&'a str>)>,
    rest: Vec<&'a str>,
}

impl<'a> Arguments<'a> {
    fn new(all: &'a [String]) -> Self {
        let mut result = Self { options: Vec::new(), rest: Vec::new() };
        let mut is_rest = false;
        for a in all {
            match a.strip_prefix("--") {
                Some("") if !is_rest => is_rest = true,
                Some(option) if !is_rest => result.options.push(option.split_once('=').map_or((option, None), |(n, v)| (n, Some(v)))),
                _ => result.rest.push(a),
            }
        }
        result
    }

    fn flag(&mut self, name: &str) -> Result<bool, String> {
        match self.options.iter().position(|(n, _)| *n == name).map(|i| self.options.remove(i)) {
            Some((_, Some(_))) => Err(format!("--{name} takes no value")),
            found => Ok(found.is_some()),
        }
    }

    fn value(&mut self, name: &str) -> Result<Option<&'a str>, String> {
        match self.options.iter().position(|(n, _)| *n == name).map(|i| self.options.remove(i)) {
            Some((_, None)) => Err(format!("--{name} needs a value: --{name}=…")),
            found => Ok(found.and_then(|(_, v)| v)),
        }
    }
}

fn run(arguments: &[String]) -> Result<String, String> {
    let mut a = Arguments::new(arguments);
    if a.flag("help")? || a.rest.first().is_none_or(|c| *c == "help") {
        return Ok(format!("{PROGRAM}-bookmarks [--file=FILE] COMMAND\n{HELP}\n"));
    }
    let file = a.value("file")?.map_or_else(standard_file, |f| Ok(f.into()))?;
    let command = a.rest.remove(0);
    let folder = a.value("folder")?.map(parse_path);
    let (json, first, all) = (a.flag("json")?, a.flag("first")?, a.flag("all")?);
    let (url, title, to, format) = (a.value("url")?, a.value("title")?, a.value("to")?, a.value("format")?);
    if let Some((name, _)) = a.options.first() {
        return Err(format!("unknown option --{name}"));
    }
    let given = [
        ("folder", folder.is_some(), &["add", "remove", "change", "import"][..]),
        ("json", json, &["list", "find"]),
        ("first", first, &["add"]),
        ("all", all, &["remove-folder"]),
        ("url", url.is_some(), &["change"]),
        ("title", title.is_some(), &["change"]),
        ("to", to.is_some(), &["change"]),
        ("format", format.is_some(), &["export"]),
    ];
    if let Some((name, ..)) = given.iter().find(|(_, given, commands)| *given && !commands.contains(&command)) {
        return Err(format!("{command} has no option --{name}"));
    }
    let rest = &a.rest;
    let need = |from: usize, to: usize| match rest.len() {
        n if n < from => Err(format!("{command}: something is missing. See {PROGRAM}-bookmarks help")),
        n if n > to => Err(format!("{command}: too many arguments")),
        _ => Ok(()),
    };
    match command {
        "list" => {
            need(0, 1)?;
            let mut outline = read(&file)?.0;
            if let Some(path) = rest.first().map(|f| parse_path(f)) {
                existing(&outline, &path)?;
                outline.folders.retain(|f| f.path.is_empty() || f.path.starts_with(&path));
                if !path.is_empty() {
                    outline.folders[0].entries.clear();
                }
            }
            Ok(show(&outline, json))
        }
        "find" => {
            need(1, usize::MAX)?;
            let words: Vec<String> = rest.iter().flat_map(|w| w.split_whitespace()).map(str::to_lowercase).collect();
            let mut outline = read(&file)?.0;
            for f in &mut outline.folders {
                let path = write_path(&f.path).to_lowercase();
                f.entries.retain(|e| {
                    let text = format!("{path}\n{}\n{}", e.url, e.title).to_lowercase();
                    words.iter().all(|w| text.contains(w))
                });
            }
            outline.folders.retain(|f| f.path.is_empty() || !f.entries.is_empty());
            Ok(show(&outline, json))
        }
        "folders" => {
            need(0, 0)?;
            Ok(read(&file)?.0.folders.iter().skip(1).map(|f| write_path(&f.path) + "\n").collect())
        }
        "add" => {
            need(1, usize::MAX)?;
            let entry = checked(Entry::new(rest[0], &rest[1..].join(" ")))?;
            edit(&file, |o| {
                let at = o.folder(&folder.unwrap_or_default());
                let entries = &mut o.folders[at].entries;
                if entries.iter().any(|e| e.url == entry.url) {
                    return Err(format!("{} is already there", entry.url));
                }
                entries.insert(if first { 0 } else { entries.len() }, entry);
                Ok(())
            })
        }
        "remove" => {
            need(1, usize::MAX)?;
            edit(&file, |o| {
                for text in rest {
                    let (f, e) = find(o, folder.as_deref(), text)?;
                    o.folders[f].entries.remove(e);
                }
                Ok(())
            })
        }
        "change" => {
            need(1, 1)?;
            if url.is_none() && title.is_none() && to.is_none() {
                return Err("change needs --url, --title or --to".into());
            }
            edit(&file, |o| {
                let (f, e) = find(o, folder.as_deref(), rest[0])?;
                let old = o.folders[f].entries[e].clone();
                let new = checked(Entry::new(url.unwrap_or(&old.url), title.unwrap_or(&old.title)))?;
                match to.map(parse_path) {
                    Some(path) if path != o.folders[f].path => {
                        o.folders[f].entries.remove(e);
                        let at = o.folder(&path);
                        o.folders[at].entries.push(new);
                    }
                    _ => o.folders[f].entries[e] = new,
                }
                Ok(())
            })
        }
        "add-folder" => {
            need(1, usize::MAX)?;
            edit(&file, |o| {
                for path in rest {
                    o.folder(&parse_path(path));
                }
                Ok(())
            })
        }
        "remove-folder" => {
            need(1, usize::MAX)?;
            edit(&file, |o| {
                for text in rest {
                    let path = parse_path(text);
                    existing(o, &path)?;
                    if path.is_empty() {
                        return Err("this is not a folder".into());
                    }
                    if !all && o.folders.iter().any(|f| f.path.starts_with(&path) && (f.path != path || !f.entries.is_empty())) {
                        return Err(format!("{text} is not empty. --all removes it with everything in it"));
                    }
                    o.folders.retain(|f| !f.path.starts_with(&path));
                }
                Ok(())
            })
        }
        "rename-folder" => {
            need(2, 2)?;
            let (from, to) = (parse_path(rest[0]), parse_path(rest[1]));
            edit(&file, |o| {
                existing(o, &from)?;
                if from.is_empty() || to.is_empty() {
                    return Err("this is not a folder".into());
                }
                if o.find(&to).is_some() {
                    return Err(format!("{} exists already", rest[1]));
                }
                if to.starts_with(&from) {
                    return Err("a folder cannot be moved into itself".into());
                }
                for f in o.folders.iter_mut().filter(|f| f.path.starts_with(&from)) {
                    f.path.splice(..from.len(), to.iter().cloned());
                }
                // The folders above it, and a place after them.
                if to.len() > 1 {
                    let (moved, mut others) = std::mem::take(&mut o.folders).into_iter().partition::<Vec<_>, _>(|f| f.path.starts_with(&to));
                    std::mem::swap(&mut o.folders, &mut others);
                    o.folder(&to[..to.len() - 1]);
                    o.folders.extend(moved);
                }
                Ok(())
            })
        }
        "sort" => {
            need(0, 1)?;
            let path = rest.first().map(|f| parse_path(f));
            edit(&file, |o| {
                existing(o, path.as_deref().unwrap_or_default())?;
                for f in o.folders.iter_mut().filter(|f| path.as_ref().is_none_or(|p| f.path == *p)) {
                    f.entries.sort_by_cached_key(|e| (if e.title.is_empty() { &e.url } else { &e.title }).to_lowercase());
                }
                Ok(())
            })
        }
        "import" => {
            need(0, 1)?;
            let text = match rest.first() {
                Some(name) => fs::read(name).map_err(|e| format!("{name}: {e}"))?,
                None => {
                    if std::io::stdin().is_terminal() {
                        eprintln!("Reading from standard input.");
                    }
                    let mut text = Vec::new();
                    std::io::stdin().read_to_end(&mut text).map_err(|e| e.to_string())?;
                    text
                }
            };
            let new = understand(&String::from_utf8_lossy(&text))?;
            let mut count = (0, 0);
            edit(&file, |o| {
                for f in &new.folders {
                    let path = [folder.clone().unwrap_or_default(), f.path.clone()].concat();
                    let at = o.folder(&path);
                    for e in &f.entries {
                        let is_new = !o.folders[at].entries.iter().any(|x| x.url == e.url);
                        *if is_new { &mut count.0 } else { &mut count.1 } += 1;
                        if is_new {
                            o.folders[at].entries.push(e.clone());
                        }
                    }
                }
                Ok(())
            })?;
            Ok(format!("{} added, {} were already there\n", count.0, count.1))
        }
        "export" => {
            need(0, 1)?;
            let outline = read(&file)?.0;
            let text = match format.unwrap_or("html") {
                "html" => html(&outline)?,
                "json" => show(&outline, true),
                "text" => outline.to_string(),
                other => return Err(format!("unknown format {other}: html, json or text")),
            };
            match rest.first() {
                Some(name) => fs::write(name, text).map(|()| String::new()).map_err(|e| format!("{name}: {e}")),
                None => Ok(text),
            }
        }
        "check" => {
            need(0, 0)?;
            read(&file).map(|_| String::new())
        }
        "edit" => {
            need(0, 0)?;
            let editor = ["VISUAL", "EDITOR"].iter().find_map(|n| std::env::var(n).ok().filter(|v| !v.is_empty())).unwrap_or("vi".into());
            // As everywhere, this may contain options.
            let status = std::process::Command::new("sh").args(["-c", &format!("{editor} \"$1\""), "sh"]).arg(&file).status();
            match status {
                Ok(s) if s.success() => read(&file).map(|_| String::new()),
                Ok(s) => Err(format!("{editor}: {s}")),
                Err(e) => Err(format!("{editor}: {e}")),
            }
        }
        "path" => Ok(format!("{}\n", file.display())),
        _ => Err(format!("unknown command {command}. See {PROGRAM}-bookmarks help")),
    }
}

fn checked(e: Entry) -> Result<Entry, String> {
    Outline::parse(&e.url).map(|_| e).map_err(|errors| errors[0].message.clone())
}

fn existing(o: &Outline, path: &[String]) -> Result<(), String> {
    o.find(path).map(drop).ok_or_else(|| format!("there is no folder {}", write_path(path)))
}

/// The bookmark with this address or title, or the only one that begins like this.
fn find(o: &Outline, folder: Option<&[String]>, text: &str) -> Result<(usize, usize), String> {
    if let Some(path) = folder {
        existing(o, path)?;
    }
    let all = || {
        let folders = o.folders.iter().enumerate().filter(|(_, f)| folder.is_none_or(|p| f.path == p));
        folders.flat_map(|(i, f)| f.entries.iter().enumerate().map(move |(j, e)| ((i, j), e)))
    };
    let lower = text.to_lowercase();
    let tests: [&dyn Fn(&Entry) -> bool; 3] = [&|e| e.url == text, &|e| e.title == text, &|e| {
        e.url.starts_with(text) || e.title.to_lowercase().starts_with(&lower)
    }];
    for test in tests {
        let found: Vec<_> = all().filter(|(_, e)| test(e)).collect();
        match found[..] {
            [] => {}
            [(at, _)] => return Ok(at),
            _ => {
                let lines: String = found.iter().map(|((i, _), e)| format!("\n  {} {} [{}]", e.url, e.title, write_path(&o.folders[*i].path))).collect();
                return Err(format!("\"{text}\" fits several bookmarks (--folder=… helps):{lines}"));
            }
        }
    }
    Err(format!("there is no bookmark \"{text}\""))
}

// ---- The file ----

fn read(file: &Path) -> Result<(Outline, String), String> {
    let text = match fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{}: {e}", file.display())),
    };
    match Outline::parse(&text) {
        Ok(o) => Ok((o, text)),
        Err(errors) => Err(errors.iter().map(|e| format!("{}:{}: {}", file.display(), e.line, e.message)).collect::<Vec<_>>().join("\n")),
    }
}

/// Changes the file, which the browser or another instance must not do at the same time.
fn edit(file: &Path, change: impl FnOnce(&mut Outline) -> Result<(), String>) -> Result<String, String> {
    let fail = |e: std::io::Error| format!("{}: {e}", file.display());
    let _lock = files::lock(file).map_err(fail)?;
    let (mut outline, old) = read(file)?;
    let before = outline.clone();
    change(&mut outline)?;
    if outline != before {
        files::write(file, keep_comments(&old, &outline.to_string()).as_bytes()).map_err(fail)?;
    }
    Ok(String::new())
}

// ---- Formats ----

fn show(o: &Outline, json: bool) -> String {
    if !json {
        return o.to_string();
    }
    let all: Vec<Value> = o
        .folders
        .iter()
        .flat_map(|f| f.entries.iter().map(move |e| json!({"url": e.url, "title": e.title, "folder": write_path(&f.path)})))
        .collect();
    serde_json::to_string_pretty(&all).expect("JSON") + "\n"
}

fn html(o: &Outline) -> Result<String, String> {
    let mut store = Store::new("0000000000000000");
    store.apply(&o.changes(&store, 0), 1)?;
    Ok(bookmarks::export(&store))
}

fn understand(text: &str) -> Result<Outline, String> {
    let start = text.trim_start_matches('\u{feff}').trim_start();
    if start.starts_with('<') {
        let mut store = Store::new("0000000000000000");
        let (changes, _) = bookmarks::import(&store, start)?;
        store.apply(&changes, 1)?;
        return Ok(Outline::from_store(&store));
    }
    // A folder in the text format also starts with a bracket.
    if start.starts_with('[')
        && let Ok(Value::Array(all)) = serde_json::from_str(start)
    {
        let mut outline = Outline::default();
        for v in all {
            let part = |name: &str| v[name].as_str().unwrap_or("");
            let at = outline.folder(&parse_path(part("folder")));
            outline.folders[at].entries.push(checked(Entry::new(part("url"), part("title")))?);
        }
        return Ok(outline);
    }
    Outline::parse(text).map_err(|errors| format!("line {}: {}", errors[0].line, errors[0].message))
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_manual::{Block, Entry};
    use std::collections::BTreeSet;

    #[test]
    fn manual() {
        let page = browser_manual::find("bookmarks").unwrap();
        let commands = page.section("Commands");
        let entries: Vec<Entry> = page.entries().filter(|e| commands.contains(&Block::Entry(e.name.into(), (e.usage != e.name).then(|| e.usage.into())))).collect();
        // The short help has the same commands, in the same order, with the same options.
        let lines: Vec<&str> = HELP.lines().filter_map(|l| l.strip_prefix("  ")).collect();
        let names: Vec<&str> = lines.iter().map(|l| l.split(' ').next().unwrap()).chain(["help"]).collect();
        assert_eq!(names, entries.iter().map(|e| e.name).collect::<Vec<_>>());
        let options = |text: &str| text.split(['[', ' ', ']', '=']).filter(|w| w.starts_with("--")).map(str::to_string).collect::<BTreeSet<_>>();
        for (line, e) in lines.iter().zip(&entries) {
            let usage = line.split("   ").next().unwrap();
            assert_eq!(options(usage), options(e.usage), "{}", e.name);
        }
        // The example of the file is right.
        for b in page.section("The file") {
            if let Block::Code(_, text) = b {
                assert_eq!(Outline::parse(text).unwrap().folders.len(), 3);
            }
        }
    }

    struct Trial(PathBuf);

    impl Trial {
        fn new(name: &str, text: &str) -> Self {
            let directory = std::env::temp_dir().join(format!("browser-bookmarks-{}-{name}", std::process::id()));
            fs::create_dir_all(&directory).unwrap();
            fs::write(directory.join("b"), text).unwrap();
            Self(directory)
        }

        fn try_run(&self, line: &[&str]) -> Result<String, String> {
            let file = format!("--file={}", self.0.join("b").display());
            run(&[&file].into_iter().map(|s| s.to_string()).chain(line.iter().map(|s| s.to_string())).collect::<Vec<_>>())
        }

        fn run(&self, line: &str) -> String {
            self.try_run(&line.split(' ').collect::<Vec<_>>()).unwrap()
        }

        fn text(&self) -> String {
            fs::read_to_string(self.0.join("b")).unwrap()
        }
    }

    impl Drop for Trial {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const TEXT: &str = "# Mine\n\n# The first\nhttps://a.example/ Alpha\n\n[News]\nhttps://n.example/ New\nhttps://b.example/ Beta\n";

    #[test]
    fn changes() {
        let t = Trial::new("changes", TEXT);
        t.run("add https://c.example/ Two words");
        t.run("add --folder=News/Science --first https://s.example/");
        t.run("change --title=Gamma https://a.example/");
        t.run("change --to=News gam");
        t.run("change --url=https://new.example/ New");
        t.run("remove beta https://s.example/");
        assert_eq!(
            t.text(),
            "# Mine\n\nhttps://c.example/ Two words\n\n[News]\nhttps://new.example/ New\n# The first\nhttps://a.example/ Gamma\n\n[News/Science]\n"
        );
    }

    #[test]
    fn mistakes_change_nothing() {
        let t = Trial::new("mistakes", TEXT);
        for (line, part) in [
            ("remove nothing", "there is no bookmark"),
            ("remove https://", "fits several"),
            ("add no-address", "not an address"),
            ("add https://a.example/ Again", "already there"),
            ("remove-folder News", "not empty"),
            ("remove-folder Other", "no folder"),
            ("rename-folder News News/Old", "into itself"),
            ("change https://a.example/", "needs --url"),
            ("list --first", "no option"),
            ("nonsense", "unknown command"),
            ("export --format=x", "unknown format"),
        ] {
            let e = t.try_run(&line.split(' ').collect::<Vec<_>>()).unwrap_err();
            assert!(e.contains(part), "{line}: {e}");
        }
        assert_eq!(t.text(), TEXT);
        fs::write(t.0.join("b"), "https://a.example/\nwrong line").unwrap();
        assert!(t.try_run(&["check"]).unwrap_err().contains("b:2: "));
        assert!(t.try_run(&["add", "https://x.example/"]).is_err());
    }

    #[test]
    fn folders() {
        let t = Trial::new("folders", TEXT);
        t.run("rename-folder News Old/Press");
        t.run("add-folder Empty/Inner");
        assert_eq!(t.run("folders"), "Old\nOld/Press\nEmpty\nEmpty/Inner\n");
        t.run("sort Old/Press");
        t.run("remove-folder --all Empty");
        assert_eq!(t.text(), "# Mine\n\n# The first\nhttps://a.example/ Alpha\n\n[Old]\n\n[Old/Press]\nhttps://b.example/ Beta\nhttps://n.example/ New\n");
    }

    #[test]
    fn formats() {
        let t = Trial::new("formats", TEXT);
        assert_eq!(t.run("find news be"), "\n[News]\nhttps://b.example/ Beta\n");
        assert_eq!(t.run("list News"), "\n[News]\nhttps://n.example/ New\nhttps://b.example/ Beta\n");
        let all = t.run("list --json");
        assert_eq!(serde_json::from_str::<Value>(&all).unwrap()[1], json!({"url": "https://n.example/", "title": "New", "folder": "News"}));
        for format in ["html", "json", "text"] {
            let file = t.0.join("x");
            t.try_run(&["export", &format!("--format={format}"), file.to_str().unwrap()]).unwrap();
            let other = Trial::new(&format!("formats-{format}"), "");
            assert_eq!(other.try_run(&["import", file.to_str().unwrap()]).unwrap(), "3 added, 0 were already there\n");
            assert_eq!(other.text(), t.run("list"), "{format}");
            assert_eq!(other.try_run(&["import", file.to_str().unwrap()]).unwrap(), "0 added, 3 were already there\n");
        }
        assert!(!t.run("export").contains("ADD_DATE"));
    }
}
