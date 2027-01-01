//! What Rust's library does not offer of Linux: signals and changes of files. All of it is here.

use std::ffi::CString;
use std::io::{self, Read};
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};

/// The user this program runs as.
pub fn user() -> u32 {
    // SAFETY: always succeeds.
    unsafe { libc::geteuid() }
}

/// Creates a directory that only the user can open, and makes sure that it is one.
pub fn private_directory(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    let about = std::fs::symlink_metadata(path)?;
    if !about.is_dir() || about.uid() != user() {
        return Err(io::Error::other("this directory belongs to somebody else"));
    }
    if about.mode() & 0o077 != 0 {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

static SIGNALS: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_signal(_: i32) {
    let byte = 1u8;
    // SAFETY: `write` may be called here, and the pipe is never closed.
    unsafe { libc::write(SIGNALS.load(Ordering::Relaxed), (&raw const byte).cast(), 1) };
}

/// Calls something when the system asks the program to end. To be called after the engine has
/// started, because that changes signals, too.
pub fn on_end(then: impl Fn() + Send + 'static) -> io::Result<()> {
    let mut ends = [0; 2];
    // SAFETY: there is space for two numbers, and the first one is not used anywhere else.
    let mut from = unsafe {
        if libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC) != 0 {
            return Err(io::Error::last_os_error());
        }
        std::fs::File::from(OwnedFd::from_raw_fd(ends[0]))
    };
    SIGNALS.store(ends[1], Ordering::Relaxed);
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: the function only does what is allowed in it.
        unsafe { libc::signal(signal, on_signal as extern "C" fn(i32) as libc::sighandler_t) };
    }
    std::thread::spawn(move || {
        let mut byte = [0];
        while from.read_exact(&mut byte).is_ok() {
            then();
        }
    });
    Ok(())
}

/// Calls something with the path of each file in these directories that was written or removed.
pub fn watch(directories: &[PathBuf], then: impl Fn(PathBuf) + Send + 'static) -> io::Result<()> {
    // SAFETY: the number is checked, and not used anywhere else.
    let mut from = unsafe {
        let fd = libc::inotify_init1(libc::IN_CLOEXEC);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        std::fs::File::from(OwnedFd::from_raw_fd(fd))
    };
    let mut watched = Vec::new();
    for directory in directories {
        let name = CString::new(directory.as_os_str().as_bytes())?;
        let what = libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_MOVED_FROM | libc::IN_DELETE;
        // SAFETY: the name ends with a zero and lives long enough.
        let id = unsafe { libc::inotify_add_watch(std::os::fd::AsRawFd::as_raw_fd(&from), name.as_ptr(), what) };
        if id >= 0 {
            watched.push((id, directory.clone()));
        }
    }
    std::thread::spawn(move || {
        let mut buffer = [0u8; 16384];
        while let Ok(n @ 1..) = from.read(&mut buffer) {
            // Each event: where, what, cookie, size of the name (four bytes each), name with zeros.
            let mut events = &buffer[..n];
            while events.len() >= 16 {
                let number = |at: usize| i32::from_ne_bytes([events[at], events[at + 1], events[at + 2], events[at + 3]]);
                let (id, size) = (number(0), number(12) as usize);
                let Some(name) = events.get(16..16 + size) else { break };
                let name = &name[..name.iter().position(|b| *b == 0).unwrap_or(size)];
                if let Some((_, directory)) = watched.iter().find(|(w, _)| *w == id) {
                    then(directory.join(std::ffi::OsStr::from_bytes(name)));
                }
                events = &events[16 + size..];
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn changes_of_files() {
        let directory = std::env::temp_dir().join(format!("browser-watch-{}", std::process::id()));
        private_directory(&directory).unwrap();
        assert_eq!(std::fs::metadata(&directory).unwrap().mode() & 0o777, 0o700);
        let (to, from) = std::sync::mpsc::channel();
        watch(std::slice::from_ref(&directory), move |p| drop(to.send(p))).unwrap();
        let next = || from.recv_timeout(Duration::from_secs(10)).unwrap();
        std::fs::write(directory.join("a"), "1").unwrap();
        assert_eq!(next(), directory.join("a"));
        std::fs::rename(directory.join("a"), directory.join("bc")).unwrap();
        assert_eq!((next(), next()), (directory.join("a"), directory.join("bc")));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn directories_of_others() {
        std::os::unix::fs::symlink("/", std::env::temp_dir().join(format!("browser-link-{}", std::process::id()))).unwrap();
        let link = std::env::temp_dir().join(format!("browser-link-{}", std::process::id()));
        assert!(private_directory(&link).is_err());
        std::fs::remove_file(link).unwrap();
    }
}
