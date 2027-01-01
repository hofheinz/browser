//! Runs other programs, and waits for them. Only for other threads than the first one.

use std::io::Write;
use std::ffi::OsString;
use std::process::{Command, Stdio};
use std::sync::Mutex;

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

impl Program {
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
        assert!(Program { words: vec!["/nonexistent".into()], ..Program::default() }.run().unwrap_err().contains("No such file"));
    }
}
