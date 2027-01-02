//! A web browser controlled by commands, keys and a configuration file. See DESIGN.md.

mod app;
// Without an engine, which is only for tests, nothing uses all of it.
#[cfg_attr(not(feature = "qt"), allow(dead_code))]
mod backend;
mod bars;
mod commands;
mod config;
mod dark;
mod forms;
mod guard;
mod http;
mod keys;
mod language;
#[cfg(test)]
mod manual;
mod pointer;
mod programs;
mod remote;
mod settings;
mod sites;
mod system;

use app::{App, Paths, Shell};
use backend::Setup;
use browser_manual::PROGRAM;
use config::{Config, Mistake};
use remote::{Request, Role};
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;

fn usage() -> String {
    format!(
        "Usage: {PROGRAM} [options] [address | words to search for | ':command'] …

  --config <file>  Configuration file. Bookmarks, rules and filters are in the same directory.
  --data <folder>  Everything else that is stored. Another folder is another browser.
  --help
  --version

If the browser is running, it opens the addresses in new tabs and runs the commands there.
':get {{url}}' prints the address of the current page, for example.
The manual is in the browser: browser:help. The same as manpages, {PROGRAM}(1), {PROGRAM}(5)
and others, is in the package {PROGRAM}-doc on Alpine Linux; the package mandoc shows them.
"
    )
}

/// 32 characters that nobody can guess.
pub fn random_hex() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the system provides random numbers");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn directory(variable: &str, usual: &str) -> PathBuf {
    let home = || PathBuf::from(std::env::var_os("HOME").unwrap_or("/".into())).join(usual);
    std::env::var_os(variable).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(home).join(PROGRAM)
}

#[derive(Debug, Default, PartialEq)]
struct Options {
    config: Option<PathBuf>,
    data: Option<PathBuf>,
    arguments: Vec<String>,
    /// Only print this.
    print: Option<String>,
}

fn options(arguments: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options::default();
    let mut arguments = arguments;
    let mut only_arguments = false;
    while let Some(a) = arguments.next() {
        if only_arguments || !a.starts_with("--") {
            options.arguments.push(a);
            continue;
        }
        let (name, value) = match a.split_once('=') {
            Some((n, v)) => (n.to_string(), Some(v.to_string())),
            None => (a, None),
        };
        let mut path = || value.clone().or_else(|| arguments.next()).filter(|v| !v.is_empty()).map(PathBuf::from).ok_or(format!("{name} needs a path"));
        match name.as_str() {
            "--" => only_arguments = true,
            "--config" => options.config = Some(path()?),
            "--data" => options.data = Some(path()?),
            "--help" => options.print = Some(usage()),
            "--version" => options.print = Some(format!("{PROGRAM} {}\n", env!("CARGO_PKG_VERSION"))),
            _ => return Err(format!("unknown option {name}")),
        }
    }
    Ok(options)
}

/// A file that was named on the command line means the one in the directory of the shell.
fn argument(text: String) -> String {
    let path = PathBuf::from(&text);
    if text.starts_with(':') || guard::is_web(&text) || !path.exists() {
        return text;
    }
    std::path::absolute(&path).map_or(text, |p| p.display().to_string())
}

fn paths(options: &Options) -> Result<Paths, String> {
    let fail = |p: &PathBuf, e: std::io::Error| format!("{}: {e}", p.display());
    let absolute = |p: &PathBuf| std::path::absolute(p).map_err(|e| fail(p, e));
    let config = match &options.config {
        Some(c) => absolute(c)?,
        None => directory("XDG_CONFIG_HOME", ".config").join("config"),
    };
    let usual = directory("XDG_DATA_HOME", ".local/share");
    let data = options.data.as_ref().map_or(Ok(usual.clone()), absolute)?;
    let runtime = match std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute()) {
        Some(d) => d.join(PROGRAM),
        None => std::env::temp_dir().join(format!("{PROGRAM}-{}", system::user())),
    };
    // Another browser needs another socket.
    let runtime = if data == usual {
        runtime.join("main")
    } else {
        let name = data.display().to_string().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        runtime.join(format!("{name:016x}"))
    };
    for d in [runtime.parent().map(PathBuf::from).unwrap_or_default(), runtime.clone(), data.clone()] {
        system::private_directory(&d).map_err(|e| fail(&d, e))?;
    }
    // The bookmarks are there too. If it exists, its permissions are up to the user.
    if let Some(d) = config.parent().filter(|d| !d.exists()) {
        system::private_directory(d).map_err(|e| fail(&d.into(), e))?;
    }
    Ok(Paths { config, data, runtime })
}

/// Languages for the choice of filter lists: those that pages are told, and that of the system.
fn languages(setting: &str) -> Vec<String> {
    let asked = setting.split(',').filter_map(|l| l.split(';').next()).map(str::trim);
    let own = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|v| !v.is_empty()));
    let own = own.map(|l| l.split(['.', '@']).next().unwrap_or("").replace('_', "-")).filter(|l| !matches!(l.as_str(), "C" | "POSIX"));
    let mut all: Vec<String> = Vec::new();
    for l in asked.map(str::to_string).chain(own) {
        if !l.is_empty() && !all.contains(&l) {
            all.push(l);
        }
    }
    all
}

fn run() -> Result<ExitCode, String> {
    let options = options(std::env::args().skip(1))?;
    if let Some(text) = options.print {
        print!("{text}");
        return Ok(ExitCode::SUCCESS);
    }
    if system::user() == 0 {
        return Err("as root, pages would run without a sandbox. Please start the browser as another user".into());
    }
    let paths = paths(&options)?;
    let request = Request { arguments: options.arguments.into_iter().map(argument).collect() };
    let lock = match remote::join(&paths.runtime, &request).map_err(|e| e.to_string())? {
        Role::First(lock) => lock,
        Role::Second(answer) => {
            for line in answer.lines {
                println!("{line}");
            }
            return Ok(if answer.failed { ExitCode::FAILURE } else { ExitCode::SUCCESS });
        }
    };
    let (config, mut mistakes) = Config::load(&paths.config, true);
    let s = &config.settings;
    let scheme = format!("x{}", random_hex());
    let guard = guard::Guard::open(&paths.data.join("rules"), &paths.data, &languages(s.get("languages")), &scheme);
    let guard = Arc::new(guard.map_err(|e| format!("{}: {e}", paths.data.display()))?);
    guard.engine.set_kind("desktop")?;
    let (sites, stored) = (paths.data.join("sites"), guard.clone());
    let tidy = || app::data::tidy(&sites, !stored.stored_sites(true).is_empty(), stored.may_keep_cookies()).map_err(|e| format!("{}: {e}", sites.display()));
    // Also now, as the last time may have ended with a crash.
    tidy()?;
    app::data::refuse_visited_links(&sites).map_err(|e| format!("{}: {e}", sites.display()))?;
    let flags = language::words(s.get("engine.flags"))?.iter().map(|w| w.expand(&|_| None)).collect();
    let size = s.get("pointer.size").parse().unwrap_or(0.0) as u32;
    if let Err(text) = pointer::prepare(s.get("pointer.theme"), size, &paths.runtime) {
        mistakes.push(Mistake { file: "pointer.theme".into(), line: 0, text });
    }
    let setup = Setup {
        name: PROGRAM.into(),
        storage: sites.clone(),
        cache: paths.runtime.join("cache"),
        user_agent: s.get("user-agent").into(),
        languages: s.get("languages").into(),
        scheme,
        prefers_dark: (s.get("color-scheme") != "system").then(|| s.get("color-scheme") == "dark"),
        flags,
    };
    let code = backend::run(setup, guard.clone(), move |backend| {
        guard.set_waker(backend.waker());
        let mut app = App::new(backend, guard, paths.clone(), config);
        let remote = app.remote();
        let end = remote.clone();
        if let Err(e) = system::on_end(move || end.run(App::end)) {
            eprintln!("{e}");
        }
        if let Err(e) = remote::listen(&paths.runtime, remote) {
            app.error(format!("other programs cannot reach the browser: {e}"));
        }
        let shell = Rc::new(Shell::new(app));
        shell.act(move |app| app.start(request, mistakes));
        shell
    });
    if let Err(e) = tidy() {
        eprintln!("{e}");
    }
    drop(lock);
    Ok(ExitCode::from(code as u8))
}

fn main() -> ExitCode {
    run().unwrap_or_else(|e| {
        eprintln!("{PROGRAM}: {e}");
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(all: &[&str]) -> Result<Options, String> {
        options(all.iter().map(|a| a.to_string()))
    }

    #[test]
    fn command_line() {
        let o = parse(&["--data", "/x", "--config=/y", "a", ":open b", "--", "--c"]).unwrap();
        assert_eq!((o.data, o.config), (Some("/x".into()), Some("/y".into())));
        assert_eq!(o.arguments, ["a", ":open b", "--c"]);
        assert!(parse(&["--data"]).is_err() && parse(&["--dat"]).is_err() && parse(&["--config="]).is_err());
        assert!(parse(&["--version"]).unwrap().print.unwrap().starts_with(&format!("{PROGRAM} 0.")));
        assert_eq!(argument("/".into()), "/");
        assert_eq!(argument(":/".into()), ":/");
        assert!(argument("src".into()).starts_with('/') || !PathBuf::from("src").exists());
    }

    #[test]
    fn languages_of_lists() {
        let all = languages("de-CH,de;q=0.9,en;q=0.5");
        assert_eq!(all[..3], ["de-CH", "de", "en"]);
    }

    #[test]
    fn random() {
        assert!(random_hex().len() == 32 && random_hex() != random_hex());
    }
}
