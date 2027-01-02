//! Files that people edit, too.

use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

/// Replaces a file as a whole, so that it is never half written. A new one can
/// only be read by the user. If it is a link, the link stays.
pub fn write(path: &Path, content: &[u8]) -> io::Result<()> {
    let target = fs::canonicalize(path);
    let path = target.as_deref().unwrap_or(path);
    if let Some(directory) = path.parent() {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(directory)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".new{}", std::process::id()));
    let new = path.with_file_name(name);
    let mode = fs::metadata(path).map_or(0o600, |m| m.permissions().mode() & 0o777);
    let result = (|| {
        let _ = fs::remove_file(&new);
        let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(mode).open(&new)?;
        file.write_all(content)?;
        file.sync_all()?;
        fs::rename(&new, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&new);
    }
    result
}

/// While this exists, no other program that asks for the same file can change it.
pub struct Lock(#[expect(dead_code, reason = "closing it ends the lock")] File);

/// Waits until no other program is changing this file.
pub fn lock(path: &Path) -> io::Result<Lock> {
    let target = fs::canonicalize(path);
    let directory = target.as_deref().unwrap_or(path).parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::DirBuilder::new().recursive(true).mode(0o700).create(directory)?;
    // The file itself is replaced by each change.
    let file = File::open(directory)?;
    file.lock()?;
    Ok(Lock(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_permissions_stay() {
        let directory = std::env::temp_dir().join(format!("browser-core-files-{}", std::process::id()));
        let (real, link) = (directory.join("real/file"), directory.join("link"));
        write(&real, b"1").unwrap();
        assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o600);
        fs::set_permissions(&real, fs::Permissions::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let first = lock(&link).unwrap();
        let other = File::open(directory.join("real")).unwrap();
        assert!(other.try_lock().is_err());
        drop(first);
        other.try_lock().unwrap();
        write(&link, b"2").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!((fs::read(&real).unwrap(), fs::metadata(&real).unwrap().permissions().mode() & 0o777), (b"2".to_vec(), 0o644));
        assert_eq!(fs::read_dir(directory.join("real")).unwrap().count(), 1);
        fs::remove_dir_all(directory).unwrap();
    }
}
