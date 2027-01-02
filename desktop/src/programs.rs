//! Runs other programs, and waits for them. Once there are windows, only for other threads than the
//! first one.

use crate::language;
use std::io::Write;
use std::ffi::OsString;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::channel;
use std::time::Duration;

/// What [`set_only_here`] has changed, as it was before.
static BEFORE: Mutex<Vec<(&str, Option<OsString>)>> = Mutex::new(Vec::new());

/// Sets a variable of the environment for the libraries in this process. Programs that it runs get the
/// old value. Only for the beginning, when there are no other threads.
pub fn set_only_here(name: &'static str, value: OsString) {
    let mut before = BEFORE.lock().unwrap();
    if before.iter().all(|(n, _)| *n != name) {
        before.push((name, std::env::var_os(name)));
    }
    // SAFETY: no other thread can read the environment now.
    unsafe { std::env::set_var(name, value) };
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    /// Name and arguments.
    pub words: Vec<String>,
    pub environment: Vec<(String, String)>,
    pub input: Vec<u8>,
}

/// How long a program may take that the browser cannot go on without.
const PATIENCE: Duration = Duration::from_secs(60);

impl Program {
    /// From a text in the configuration, without any values.
    pub fn from_text(text: &str) -> Result<Self, String> {
        let words: Vec<String> = language::words(text)?.iter().map(|w| w.expand(&|_| None)).collect();
        if words.is_empty() { Err("a program is missing".into()) } else { Ok(Self { words, ..Self::default() }) }
    }

    /// What it writes, as text. After a while, nobody waits for it any more.
    pub fn output(self) -> Result<String, String> {
        self.output_within(PATIENCE)
    }

    fn output_within(self, time: Duration) -> Result<String, String> {
        let name = self.words.first().cloned().unwrap_or_default();
        let (to, from) = channel();
        std::thread::spawn(move || {
            let _ = to.send(self.run());
        });
        let output = from.recv_timeout(time).unwrap_or_else(|_| Err(format!("{name}: has not ended after {} seconds", time.as_secs())))?;
        Ok(String::from_utf8_lossy(&output).into_owned())
    }

    /// Runs it and returns what it has written. Error messages are only for its own terminal, or for
    /// ours.
    pub fn run(&self) -> Result<Vec<u8>, String> {
        let Some((name, arguments)) = self.words.split_first() else { return Err("no program is set".into()) };
        let mut command = Command::new(name);
        command.args(arguments);
        for (name, value) in BEFORE.lock().unwrap().iter() {
            match value {
                Some(v) => command.env(name, v),
                None => command.env_remove(name),
            };
        }
        command.envs(self.environment.iter().map(|(k, v)| (k, v)));
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = command.spawn().map_err(|e| format!("{name}: {e}"))?;
        let input = child.stdin.take();
        // It may write before it has read everything, or not read at all.
        let output = std::thread::scope(|s| {
            s.spawn(|| input.map(|mut i| i.write_all(&self.input)));
            child.wait_with_output()
        });
        let output = output.map_err(|e| format!("{name}: {e}"))?;
        if output.status.success() {
            return Ok(output.stdout);
        }
        Err(match output.status.code() {
            Some(127) if name == "sh" => "sh: command not found".into(),
            Some(code) => format!("{name}: ended with status {code}"),
            None => format!("{name}: {}", output.status),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str) -> Program {
        Program { words: ["sh", "-c", script].map(String::from).to_vec(), environment: vec![("X".into(), "a b".into())], input: vec![b'x'; 300_000] }
    }

    #[test]
    fn programs() {
        assert_eq!(sh("printf %s \"$X\"; wc -c").run().unwrap().trim_ascii(), b"a b300000");
        // Does not read its input.
        assert_eq!(sh("echo 1").run().unwrap(), b"1\n");
        assert_eq!(sh("exit 3").run().unwrap_err(), "sh: ended with status 3");
        // Nobody waits for one that hangs, or for what it has started.
        let start = std::time::Instant::now();
        assert_eq!(Program::from_text("sh -c 'sleep 5; echo x'").unwrap().output_within(Duration::from_millis(50)).unwrap_err(), "sh: has not ended after 0 seconds");
        assert!(start.elapsed() < Duration::from_secs(4));
        assert_eq!(Program::from_text("echo 'a  b' {url}").unwrap().output().unwrap(), "a  b {url}\n");
        assert!(Program::from_text(" ").is_err() && Program::from_text("x 'y").is_err());
        assert!(Program { words: vec!["/nonexistent".into()], ..Program::default() }.run().unwrap_err().contains("No such file"));
    }
}
