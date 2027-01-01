//! Theme and size of the mouse pointer. Under X11, Qt leaves both to a library that reads the size from
//! `XCURSOR_SIZE`, but the theme only from the X resource `Xcursor.theme`, and not from `XCURSOR_THEME`
//! like other programs. If it finds no theme, it uses the small pointers of the X server. So it gets
//! a directory that contains nothing but the right theme.

use crate::{programs, system};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::{env, fs};

/// Where the library looks without `XCURSOR_PATH`.
const USUAL: &str = "~/.local/share/icons:~/.icons:/usr/share/icons:/usr/share/pixmaps";

/// Prepares the environment for Qt. An empty theme, and the size 0, mean those of the system.
/// `directory` is for files that are only needed while the browser runs.
pub fn prepare(theme: &str, size: u32, directory: &Path) -> Result<(), String> {
    if size > 0 {
        programs::set_only_here("XCURSOR_SIZE", size.to_string().into());
    }
    let wanted = if theme.is_empty() { env::var("XCURSOR_THEME").unwrap_or_default() } else { theme.to_string() };
    if wanted.is_empty() {
        return Ok(());
    }
    let home = PathBuf::from(env::var_os("HOME").unwrap_or_default());
    let path = env::var("XCURSOR_PATH").unwrap_or(USUAL.into());
    let directories: Vec<PathBuf> = path.split(':').map(|d| d.strip_prefix("~/").map_or(d.into(), |d| home.join(d))).collect();
    let pointers = pointers(&wanted, &directories);
    if pointers.is_empty() {
        // What is wrong outside of the browser is not its business.
        return if theme.is_empty() { Ok(()) } else { Err(format!("there are no pointers with the name {theme} in {path}")) };
    }
    let all = directory.join("pointers");
    collect(&wanted, &pointers, &all).map_err(|e| format!("{}: {e}", all.display()))?;
    programs::set_only_here("XCURSOR_PATH", all.into());
    // Under Wayland, Qt needs the name.
    programs::set_only_here("XCURSOR_THEME", wanted.into());
    Ok(())
}

/// The files of a theme by the names of the shapes, with those that it inherits from others.
fn pointers(theme: &str, directories: &[PathBuf]) -> BTreeMap<OsString, PathBuf> {
    let mut pointers = BTreeMap::new();
    let mut themes = vec![theme.to_string()];
    let mut next = 0;
    while let Some(theme) = themes.get(next).cloned() {
        next += 1;
        if theme.contains('/') || theme.starts_with('.') {
            continue;
        }
        let mut inherited = None;
        // A theme can be spread over several directories.
        for d in directories.iter().map(|d| d.join(&theme)) {
            for file in fs::read_dir(d.join("cursors")).into_iter().flatten().flatten() {
                pointers.entry(file.file_name()).or_insert(file.path());
            }
            inherited = inherited.or_else(|| inherits(&d.join("index.theme")));
        }
        let new: Vec<String> = inherited.unwrap_or_default().into_iter().filter(|t| !themes.contains(t)).collect();
        themes.splice(next..next, new);
        // As in other programs, this one comes last if the theme exists.
        if next == themes.len() && !pointers.is_empty() && !themes.iter().any(|t| t == "default") {
            themes.push("default".into());
        }
    }
    pointers
}

fn inherits(file: &Path) -> Option<Vec<String>> {
    let text = String::from_utf8_lossy(&fs::read(file).ok()?).into_owned();
    let names = text.lines().find_map(|l| l.strip_prefix("Inherits")?.trim_start().strip_prefix('='))?;
    Some(names.split([',', ';', ' ', '\t']).filter(|n| !n.is_empty()).map(String::from).collect())
}

/// Makes a directory in which every theme but the wanted one is missing. Then the library takes
/// `default`, whatever the X resource says.
fn collect(theme: &str, pointers: &BTreeMap<OsString, PathBuf>, all: &Path) -> std::io::Result<()> {
    if all.exists() {
        fs::remove_dir_all(all)?;
    }
    system::private_directory(all)?;
    let files = all.join("default/cursors");
    fs::create_dir_all(&files)?;
    for (name, file) in pointers {
        symlink(std::path::absolute(file)?, files.join(name))?;
    }
    if theme == "default" { Ok(()) } else { symlink("default", all.join(theme)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes() {
        let directory = env::temp_dir().join(format!("browser-pointer-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        let file = |name: &str, text: &str| {
            let file = directory.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        };
        file("a/one/cursors/arrow", "one");
        file("b/one/cursors/arrow", "not used");
        file("b/one/cursors/hand", "one");
        // Themes can inherit from each other.
        file("b/one/index.theme", "[Icon Theme]\nName=x\nInherits = two; three\n");
        file("a/two/cursors/hand", "not used");
        file("a/two/cursors/text", "two");
        file("a/two/index.theme", "Inherits=one,../four");
        file("a/three/cursors/text", "not used");
        file("four/cursors/wait", "not used");
        file("a/default/cursors/help", "default");
        file("a/default/cursors/arrow", "not used");
        let directories = [directory.join("a"), directory.join("b"), directory.join("missing")];
        assert!(pointers("unknown", &directories).is_empty());
        assert!(pointers("../four", &directories).is_empty());
        let found = pointers("one", &directories);
        let all = directory.join("all");
        // Also if there is an old one.
        for _ in 0..2 {
            collect("one", &found, &all).unwrap();
        }
        for theme in ["one", "default"] {
            let d = all.join(theme).join("cursors");
            let read = |n: &str| fs::read_to_string(d.join(n)).unwrap();
            assert_eq!(["arrow", "hand", "text", "help"].map(read), ["one", "one", "two", "default"]);
            assert_eq!(fs::read_dir(d).unwrap().count(), 4);
        }
        fs::remove_dir_all(&directory).unwrap();
    }
}
