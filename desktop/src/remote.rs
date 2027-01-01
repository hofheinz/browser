//! One process serves all windows. Starting the program again gives the command line to the one that
//! is running, through a socket in a directory that only the user can open.

use crate::app::{App, Remote};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What was given to the program.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    /// Addresses, or words to search for, and commands, which begin with a colon.
    pub arguments: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub lines: Vec<String>,
    /// Whether one of the lines is an error.
    pub failed: bool,
}

pub enum Role {
    /// The only one. The file has to stay open.
    First(File),
    /// There is another one, which has answered.
    Second(Answer),
}

fn socket(runtime: &Path) -> PathBuf {
    runtime.join("socket")
}

/// Finds out whether the browser is running already, and gives it the request in that case.
pub fn join(runtime: &Path, request: &Request) -> io::Result<Role> {
    let lock = File::options().create(true).truncate(false).write(true).open(runtime.join("lock"))?;
    for _ in 0..200 {
        match lock.try_lock() {
            Ok(()) => return Ok(Role::First(lock)),
            Err(std::fs::TryLockError::WouldBlock) => {}
            Err(std::fs::TryLockError::Error(e)) => return Err(e),
        }
        // The other one may just be starting, or ending.
        match UnixStream::connect(socket(runtime)) {
            Ok(stream) => return send(stream, request).map(Role::Second),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    Err(io::Error::other("the browser is running, but does not answer"))
}

fn send(mut stream: UnixStream, request: &Request) -> io::Result<Answer> {
    writeln!(stream, "{}", serde_json::to_string(request)?)?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    serde_json::from_str(&line).map_err(|_| io::Error::other("the browser has ended"))
}

/// Accepts requests from now on.
pub fn listen(runtime: &Path, remote: Remote) -> io::Result<()> {
    let path = socket(runtime);
    // Left from one that has crashed, as there is a lock.
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(path)?;
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let remote = remote.clone();
            std::thread::spawn(move || serve(stream, &remote));
        }
    });
    Ok(())
}

fn serve(mut stream: UnixStream, remote: &Remote) -> Option<()> {
    let mut line = String::new();
    BufReader::new(stream.try_clone().ok()?).read_line(&mut line).ok()?;
    let request: Request = serde_json::from_str(&line).ok()?;
    stream.set_write_timeout(Some(std::time::Duration::from_secs(1))).ok()?;
    remote.run(move |app: &mut App| {
        app.when_ready(move |app| {
            if request.arguments.is_empty() {
                app.open_start_page();
            }
            // Written here, as the program may end after this.
            app.serve(request, move |_, answer| {
                let _ = writeln!(stream, "{}", serde_json::to_string(&answer).unwrap_or_default());
            });
        });
    });
    Some(())
}
