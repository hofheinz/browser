//! Writes what belongs into `/usr/share` and contains the name of the browser: the manpages and the
//! entry for menus. `browser-manual <directory>`

use browser_manual::{PROGRAM, date, desktop_entry, man, pages};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, fs, io};

fn write(directory: &Path) -> io::Result<()> {
    let file = |path: String, text: String| {
        let path = directory.join(path);
        fs::create_dir_all(path.parent().unwrap_or(directory))?;
        fs::write(path, text)
    };
    // The same every time a package is built.
    let time = env::var("SOURCE_DATE_EPOCH").ok().and_then(|t| t.parse().ok());
    let time = time.unwrap_or_else(|| SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()));
    for page in pages() {
        file(format!("man/man{}/{}", page.section, page.file()), man(page, env!("CARGO_PKG_VERSION"), &date(time)))?;
    }
    file(format!("applications/{PROGRAM}.desktop"), desktop_entry())
}

fn main() -> ExitCode {
    let Some(directory) = env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("Usage: browser-manual <directory>");
        return ExitCode::FAILURE;
    };
    if let Err(e) = write(&directory) {
        eprintln!("{}: {e}", directory.display());
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
