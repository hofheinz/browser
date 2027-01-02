//! The configuration: what is set, bound and shown, and the file it comes from.

pub use browser_core::files::write;
use crate::bars::{self, Bar};
use crate::keys::{self, Bindings, Mode};
use crate::language::{self, Ready, quote};
use crate::programs::Program;
use crate::settings::{self, Settings};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const DEFAULT: &str = include_str!("default.conf");

#[derive(Clone, Debug, Default)]
pub struct Config {
    pub settings: Settings,
    pub bindings: Bindings,
    pub aliases: BTreeMap<String, String>,
    pub bars: Vec<Bar>,
    /// Whether `bars` are still the built-in ones.
    default_bars: bool,
    /// Whether programs may not run that say what is set.
    without_programs: bool,
    /// Whether there are such programs, so that something is missing.
    pub is_incomplete: bool,
}

/// A mistake in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mistake {
    pub file: PathBuf,
    pub line: usize,
    pub text: String,
}

impl std::fmt::Display for Mistake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:", self.file.display())?;
        if self.line > 0 {
            write!(f, "{}:", self.line)?;
        }
        write!(f, " {}", self.text)
    }
}

impl Config {
    /// The state before any file is read.
    pub fn new() -> Self {
        let mut config = Self::default();
        let mut mistakes = Vec::new();
        config.run(DEFAULT, Path::new("default.conf"), None, 0, &mut mistakes);
        debug_assert!(mistakes.is_empty(), "{mistakes:?}");
        config.default_bars = true;
        config
    }

    /// Reads a file, and runs the programs that say what is set. Without them, something is missing.
    pub fn load(path: &Path, with_programs: bool) -> (Self, Vec<Mistake>) {
        let mut config = Self { without_programs: !with_programs, ..Self::new() };
        let mut mistakes = Vec::new();
        match fs::read_to_string(path) {
            Ok(text) => config.run(&text, path, path.parent(), 0, &mut mistakes),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => mistakes.push(Mistake { file: path.into(), line: 0, text: e.to_string() }),
        }
        config.without_programs = false;
        (config, mistakes)
    }

    /// `directory` is where other files are looked for.
    fn run(&mut self, text: &str, path: &Path, directory: Option<&Path>, depth: usize, mistakes: &mut Vec<Mistake>) {
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mistake = |text: String| Mistake { file: path.into(), line: i + 1, text };
            let calls = match language::parse(line, &self.aliases) {
                Ok(calls) => calls,
                Err(e) => {
                    mistakes.push(mistake(e));
                    continue;
                }
            };
            for call in calls {
                let ready = call.expand(&|_| None, None, &self.aliases);
                if ready.name == "source" && depth > 10 {
                    mistakes.push(mistake("files include each other".into()));
                } else if ready.name == "source" && ready.is("output") {
                    match self.output_of(&ready.rest) {
                        Ok(text) => self.run(&text, Path::new(&format!("output of {}", ready.rest)), directory, depth + 1, mistakes),
                        Err(e) => mistakes.push(mistake(e)),
                    }
                } else if ready.name == "source" {
                    let other = resolve(&ready.rest, directory);
                    match fs::read_to_string(&other) {
                        Ok(text) => self.run(&text, &other, other.parent(), depth + 1, mistakes),
                        Err(e) => mistakes.push(mistake(format!("{}: {e}", other.display()))),
                    }
                } else if let Err(e) = self.apply(&ready).unwrap_or_else(|| Err(format!("{} does not belong into a configuration file", ready.name))) {
                    mistakes.push(mistake(e));
                }
            }
        }
    }

    fn output_of(&mut self, program: &str) -> Result<String, String> {
        let program = Program::from_text(program)?;
        if self.without_programs {
            self.is_incomplete = true;
            return Ok(String::new());
        }
        program.output()
    }

    fn set(&mut self, call: &Ready) -> Result<(), String> {
        let (name, rest) = (call.argument(0).unwrap_or(""), call.rest.as_str());
        settings::check(name, self.settings.get_or_empty(name))?;
        if call.is("output") {
            Program::from_text(rest)?;
            if settings::is_late(name) {
                self.settings.set_later(name, rest);
                return Ok(());
            }
            let output = self.output_of(rest)?;
            return if self.is_incomplete { Ok(()) } else { self.settings.set_from(name, rest, &output) };
        }
        if rest.starts_with("--output ") {
            return Err(format!("the option belongs in front of the name: set --output {name} …"));
        }
        // It may well be meant as a program, and would go to somebody else.
        if settings::find(name).is_some_and(|d| d.kind == settings::Kind::Secret) && rest.contains(char::is_whitespace) && !rest.starts_with(['\'', '"']) {
            return Err(format!("{name} needs quotes, as it contains spaces. If it is the output of a program: set --output {name} …"));
        }
        self.settings.set(name, &unquoted(rest))
    }

    /// Runs one of the commands that change the configuration, or returns nothing.
    pub fn apply(&mut self, call: &Ready) -> Option<Result<(), String>> {
        let first = call.argument(0).unwrap_or("");
        Some(match call.name {
            "set" => self.set(call),
            "reset" => settings::check(first, self.settings.get_or_empty(first)).map(|_| self.settings.reset(first)),
            "toggle" => match settings::find(first).map(|d| d.kind) {
                Some(settings::Kind::Bool) => {
                    let value = if self.settings.is(first) { "false" } else { "true" };
                    self.settings.set(first, value)
                }
                Some(_) => Err(format!("{first} is not true or false")),
                None => settings::check(first, "").map(|_| ()),
            },
            "cycle" => match (settings::find(first), language::words(&call.rest)) {
                (Some(_), Ok(values)) => {
                    let values: Vec<String> = values.iter().map(|w| w.expand(&|_| None)).collect();
                    let now = self.settings.get(first);
                    let next = values.iter().position(|v| v == now).map_or(0, |i| (i + 1) % values.len());
                    self.settings.set(first, &values[next])
                }
                (None, _) => settings::check(first, "").map(|_| ()),
                (_, Err(e)) => Err(e),
            },
            "bind" => mode(call).and_then(|mode| {
                let keys = keys::parse(first)?;
                // Mistakes are noticed now, not when the key is pressed.
                language::parse(&call.rest, &self.aliases)?;
                self.bindings.bind(mode, keys, &call.rest);
                Ok(())
            }),
            "unbind" if call.is("all") => mode(call).map(|mode| self.bindings.clear(call.option("mode").map(|_| mode))),
            "unbind" => mode(call).and_then(|mode| {
                let keys = keys::parse(first)?;
                if self.bindings.unbind(mode, &keys) { Ok(()) } else { Err(format!("{first} is not bound")) }
            }),
            "alias" => {
                if call.rest.is_empty() {
                    self.aliases.remove(first);
                } else {
                    self.aliases.insert(first.into(), call.rest.clone());
                }
                Ok(())
            }
            "bar" => self.bar(call),
            _ => return None,
        })
    }

    fn bar(&mut self, call: &Ready) -> Result<(), String> {
        let bar = match call.argument(0) {
            Some(edge) => Some(bars::parse(edge, call.option("tabs"), &call.rest)?),
            None if call.is("none") => None,
            None => return Err("top or bottom is missing".into()),
        };
        if std::mem::take(&mut self.default_bars) {
            self.bars.clear();
        }
        self.bars.extend(bar);
        Ok(())
    }

    /// Bars added later replace the ones so far. For changes while the browser runs.
    pub fn restart_bars(&mut self) {
        self.default_bars = true;
    }
}

impl Settings {
    fn get_or_empty(&self, name: &str) -> &str {
        if settings::find(name).is_some() { self.get(name) } else { "" }
    }
}

fn mode(call: &Ready) -> Result<Mode, String> {
    let name = call.option("mode").unwrap_or("normal");
    Mode::from_name(name).ok_or_else(|| format!("unknown mode \"{name}\""))
}

/// A value that is one word in quotes, without them. Values can contain spaces either way.
fn unquoted(text: &str) -> String {
    match language::words(text).as_deref() {
        Ok([one]) if text.starts_with(['\'', '"']) => one.expand(&|_| None),
        _ => text.into(),
    }
}

/// A path, relative to a directory or the home directory.
pub fn resolve(path: &str, base: Option<&Path>) -> PathBuf {
    let path = path.trim();
    if let Some(rest) = path.strip_prefix("~/").or((path == "~").then_some(""))
        && let Some(home) = std::env::var_os("HOME")
    {
        return Path::new(&home).join(rest);
    }
    base.unwrap_or(Path::new("")).join(path)
}

/// Writes a command into the file, in place of an older one for the same thing. Without a command,
/// only removes that.
pub fn save(path: &Path, call: &Ready) -> Result<(), String> {
    // A link stays a link.
    let path = fs::canonicalize(path).unwrap_or(path.into());
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let text = edited(&text, &path, call);
    write(&path, text.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))
}

/// What a command is about: two of them with the same subject exclude each other.
fn subject(call: &Ready) -> Option<(&'static str, String)> {
    let first = call.argument(0).unwrap_or("").to_string();
    match call.name {
        "set" | "toggle" | "cycle" | "reset" => Some(("set", first)),
        "bind" | "unbind" => {
            if call.is("all") {
                return Some(("unbind --all", call.option("mode").unwrap_or("").into()));
            }
            let keys = keys::parse(&first).ok()?;
            Some(("bind", format!("{} {}", mode(call).ok()?.name(), keys::show(&keys))))
        }
        "alias" => Some(("alias", first)),
        _ => None,
    }
}

fn edited(text: &str, path: &Path, call: &Ready) -> String {
    let wanted = subject(call);
    let first = call.argument(0).unwrap_or("");
    let mode_option = call.option("mode").filter(|m| *m != "normal").map_or(String::new(), |m| format!("--mode={m} "));
    let about = |l: &str| {
        // Only lines with a single command can be replaced.
        let calls = language::parse(l, &BTreeMap::new()).ok().filter(|_| !l.trim_start().starts_with('#'))?;
        let [one] = calls.as_slice() else { return None };
        subject(&one.expand(&|_| None, None, &BTreeMap::new()))
    };
    let same = |l: &str| wanted.is_some() && about(l) == wanted;
    let mut lines: Vec<&str> = text.lines().collect();
    let line = match call.name {
        "reset" => None,
        "unbind" if call.is("all") => {
            // Only at the end, it concerns everything above.
            lines.retain(|l| !same(l));
            Some(call.option("mode").map_or("unbind --all".into(), |m| format!("unbind --all --mode={m}")))
        }
        "unbind" => {
            let rest: Vec<&str> = lines.iter().copied().filter(|l| !same(l)).collect();
            let mut config = Config::new();
            config.without_programs = true;
            config.run(&rest.join("\n"), path, path.parent(), 0, &mut Vec::new());
            let is_bound = mode(call).ok().zip(keys::parse(first).ok()).is_some_and(|(m, k)| config.bindings.get(m, &k).is_some());
            // To remove what is not there would be a mistake at the next start.
            (is_bound || config.is_incomplete).then(|| format!("unbind {mode_option}{}", quote(first)))
        }
        "bind" => Some(format!("bind {mode_option}{} {}", quote(first), call.rest).trim_end().to_string()),
        name => Some(format!("{name} {}{} {}", if call.is("output") { "--output " } else { "" }, quote(first), call.rest).trim_end().to_string()),
    };
    let from = match &wanted {
        Some(("bind", _)) => {
            let name = mode(call).map_or("", Mode::name);
            lines.iter().rposition(|l| about(l).is_some_and(|(what, mode)| what == "unbind --all" && (mode.is_empty() || mode == name))).map_or(0, |i| i + 1)
        }
        _ => 0,
    };
    // The last one counts. Earlier ones stay, as comments may refer to them.
    let at = lines.iter().rposition(|l| same(l)).filter(|i| *i >= from || line.is_none());
    match (at, line.as_deref()) {
        (Some(i), Some(new)) => lines[i] = new,
        (Some(_), None) => lines.retain(|l| !same(l)),
        (None, Some(new)) => lines.push(new),
        (None, None) => {}
    }
    lines.iter().map(|l| format!("{l}\n")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(line: &str) -> Ready {
        language::parse(line, &BTreeMap::new()).unwrap().remove(0).expand(&|_| None, None, &BTreeMap::new())
    }

    fn edited(text: &str, call: &Ready) -> String {
        super::edited(text, Path::new("c"), call)
    }

    fn with(text: &str) -> (Config, Vec<String>) {
        let mut config = Config::new();
        let mut mistakes = Vec::new();
        config.run(text, Path::new("c"), None, 0, &mut mistakes);
        (config, mistakes.iter().map(Mistake::to_string).collect())
    }

    fn bound(config: &Config, mode: Mode, keys: &str) -> Option<String> {
        config.bindings.get(mode, &keys::parse(keys).unwrap()).map(str::to_string)
    }

    #[test]
    fn defaults() {
        let c = Config::new();
        assert!(c.bars.len() == 2 && c.bindings.list(Mode::Normal).count() > 80);
        assert_eq!(bound(&c, Mode::Normal, "o").as_deref(), Some("prompt open"));
        assert_eq!(bound(&c, Mode::Normal, "go").as_deref(), Some("prompt open {url}"));
        assert_eq!(bound(&c, Mode::Normal, ":").as_deref(), Some("prompt"));
        // No binding is the beginning of another one, which would make it slow.
        for mode in Mode::ALL {
            let all: Vec<_> = c.bindings.list(mode).map(|(k, _)| k.to_vec()).collect();
            for a in &all {
                assert!(!all.iter().any(|b| b.len() > a.len() && b.starts_with(a)), "{}", keys::show(a));
            }
        }
    }

    #[test]
    fn a_mistake_does_not_stop_the_rest() {
        let (c, mistakes) = with("# comment\n\nset fnt x\nbind q\nbind <Hyper-x> back\nset scroll.step 99\n  bind q scrol up\nback\nbind q back");
        assert_eq!(c.settings.get("scroll.step"), "99");
        assert_eq!(bound(&c, Mode::Normal, "q").as_deref(), Some("back"));
        assert_eq!(
            mistakes,
            [
                "c:3: unknown setting \"fnt\"; maybe you meant \"font\"",
                "c:4: bind: command is missing",
                "c:5: unknown modifier \"hyper\" in <Hyper-x>",
                "c:7: unknown command \"scrol\"; maybe you meant \"scroll\"",
                "c:8: back does not belong into a configuration file",
            ]
        );
    }

    #[test]
    fn commands_of_the_configuration() {
        let (c, mistakes) = with(
            "set start-page 'https://a.example/'\nset font DejaVu Sans Mono 11\nset form.query pass-menu --url '{url}'\nset editor foot vi {file}\n\
             cycle tab.position next last\nbar bottom url* scroll\nalias n open --tab\nbind gw n https://w.example/\nunbind d\nbind --mode=insert <Ctrl-w> press <Ctrl-Backspace>\ntoggle images",
        );
        assert!(mistakes.is_empty(), "{mistakes:?}");
        let s = &c.settings;
        assert_eq!(with("set tab.text '  {title}  '").0.settings.get("tab.text"), "  {title}  ");
        assert_eq!((s.get("start-page"), s.get("font")), ("https://a.example/", "DejaVu Sans Mono 11"));
        assert_eq!((s.get("form.query"), s.get("editor")), ("pass-menu --url '{url}'", "foot vi {file}"));
        assert_eq!((s.get("tab.position"), s.is("images")), ("last", false));
        assert_eq!(c.bars.len(), 1);
        assert_eq!((bound(&c, Mode::Normal, "d"), bound(&c, Mode::Normal, "gw").as_deref()), (None, Some("n https://w.example/")));
        assert!(with("unbind --all\nbar --none").0.bars.is_empty());
        assert_eq!(with("unbind --all").0.bindings.list(Mode::Normal).count(), 0);
        assert!(with("unbind --all --mode=hint").0.bindings.list(Mode::Normal).count() > 0);
    }

    #[test]
    fn saving_keeps_everything_else() {
        let text = "# My settings\nset font monospace 9\n\n# Keys\nbind x stop\nbind --mode=insert x back\n#set images false\n";
        assert_eq!(edited(text, &ready("set font monospace 12")), text.replace("monospace 9", "monospace 12"));
        assert_eq!(edited(text, &ready("bind x tab-close ;; back")), text.replace("bind x stop", "bind x tab-close ;; back"));
        assert_eq!(edited(text, &ready("bind --mode=insert x stop")), text.replace("=insert x back", "=insert x stop"));
        assert_eq!(edited(text, &ready("set images true")), format!("{text}set images true\n"));
        assert_eq!(edited(text, &ready("reset font")), text.replace("set font monospace 9\n", ""));
        assert_eq!(edited(text, &ready("unbind x")), text.replace("bind x stop", "unbind x"));
        assert_eq!(edited("a", &ready("set images no")), "a\nset images no\n");
        // Without a default, there would be nothing to remove.
        let own = "bind ,x stop\nalias n open\nset images no\n";
        assert_eq!(edited(own, &ready("unbind ,x")), "alias n open\nset images no\n");
        assert_eq!(edited(own, &ready("unbind ,y")), own);
        // This is about no keys in particular, and about everything above.
        let none = format!("{own}unbind --all\n");
        assert_eq!(edited(own, &ready("unbind --all")), none);
        assert_eq!(edited(&format!("unbind --all\nbar top {{url}}\n{own}"), &ready("unbind --all")), format!("bar top {{url}}\n{none}"));
        assert_eq!(edited(&none, &ready("unbind --all --mode=hint")), format!("{none}unbind --all --mode=hint\n"));
        assert_eq!(edited(&none, &ready("bind ,x back")), format!("{none}bind ,x back\n"));
        assert_eq!(edited(&format!("{none}bind ,x back\n"), &ready("unbind ,x")), none.replace("bind ,x stop\n", ""));
        assert_eq!(edited(&format!("{own}unbind --all --mode=hint\n"), &ready("bind ,x back")), format!("{}unbind --all --mode=hint\n", own.replace("stop", "back")));
    }

    #[test]
    fn output_of_programs() {
        let (c, mistakes) = with("set --output scroll.step echo 70\ntoggle images\nset --output images sh -c 'printf \"yes\\nno\"'\nset -o sync.user false\nset --output font echo x\nset --output scroll.step false\nset --output fnt echo x\nset --output images\nset images --output echo yes");
        assert_eq!((c.settings.get("scroll.step"), c.settings.is("images"), c.settings.awaits("sync.user")), ("70", true, Some("false")));
        assert_eq!(c.settings.shown("scroll.step"), "70 (output of echo 70)");
        assert_eq!(
            mistakes,
            [
                "c:5: font must be a name and a size, like \"monospace 10\" or \"monospace 14px\", not \"x\"",
                "c:6: false: ended with status 1",
                "c:7: unknown setting \"fnt\"; maybe you meant \"font\"",
                "c:8: a program is missing",
                "c:9: the option belongs in front of the name: set --output images …",
            ]
        );
        // Whole files, where `||` is for the shell.
        let (c, mistakes) = with("source --output sh -c 'false || echo \"set scroll.step 80\"; echo; echo \"# x\"; echo bind q'\nsource --output false");
        assert_eq!(c.settings.get("scroll.step"), "80");
        assert!(mistakes.len() == 2 && mistakes[0].starts_with("output of sh -c ") && mistakes[0].ends_with(":4: bind: command is missing"), "{mistakes:?}");
        // Secrets that look like a program are not sent to anybody.
        let (c, mistakes) = with("set sync.password pass show x");
        assert!(c.settings.get("sync.password").is_empty() && mistakes[0].contains("set --output sync.password"), "{mistakes:?}");
        let (c, mistakes) = with("set sync.password ' a b '\nset sync.user me");
        assert_eq!((c.settings.get("sync.password"), c.settings.shown("sync.password").as_str(), mistakes.len()), (" a b ", "(not shown)", 0));
    }

    #[test]
    fn without_programs() {
        let directory = std::env::temp_dir().join(format!("browser-programs-{}", std::process::id()));
        let (path, mark) = (directory.join("config"), directory.join("mark"));
        write(&path, format!("set --output scroll.step sh -c 'echo x >> {0}; echo 70'\nsource --output touch {0}\nset --output sync.url touch {0}\nset images no\n", mark.display()).as_bytes()).unwrap();
        let (c, mistakes) = Config::load(&path, false);
        assert!(c.is_incomplete && mistakes.is_empty() && !mark.exists() && !c.settings.is("images"), "{mistakes:?}");
        let (c, mistakes) = Config::load(&path, true);
        assert!(!c.is_incomplete && mistakes.is_empty() && c.settings.get("scroll.step") == "70", "{mistakes:?}");
        assert_eq!(fs::read_to_string(&mark).unwrap(), "x\n");
        // To change the file is no reason to run anything.
        save(&path, &ready("unbind q")).unwrap();
        save(&path, &ready("set --save --output scroll.step echo {url} || x")).unwrap();
        save(&path, &ready("set images yes")).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("set --output scroll.step echo {url} || x\nsource ") && text.ends_with("set images yes\nunbind q\n"), "{text}");
        assert_eq!(fs::read_to_string(&mark).unwrap(), "x\n");
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn files() {
        let directory = std::env::temp_dir().join(format!("browser-config-{}", std::process::id()));
        let path = directory.join("sub/config");
        write(&path, b"source more\nset images no\n").unwrap();
        write(&path.with_file_name("more"), b"set scroll.step 7\nsource config\n").unwrap();
        let (c, mistakes) = Config::load(&path, true);
        assert_eq!((c.settings.get("scroll.step"), c.settings.is("images")), ("7", false));
        assert!(mistakes.iter().any(|m| m.text == "files include each other"));
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        save(&path, &ready("set images yes")).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "source more\nset images yes\n");
        fs::remove_dir_all(&directory).unwrap();
    }
}
