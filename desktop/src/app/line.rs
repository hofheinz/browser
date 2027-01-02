//! The line above the bars: commands that are typed, questions, and proposals for both.

use super::show::shorten;
use super::{App, Replied};
use crate::backend::{Kind, ViewId, WindowId};
use crate::commands::{self, Hint, Rest};
use crate::guard::{self, is_web};
use crate::keys::{Key, Mode, Name};
use crate::language;
use crate::settings;
use browser_core::store::Change;
use browser_core::{bookmarks, switches};
use std::path::Path;
use std::time::{Duration, Instant};

/// Keys typed so soon after a question has appeared, or after other keys, were meant for something else.
const GRACE: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Proposal {
    /// What it puts into the line.
    pub text: String,
    pub more: String,
}

#[derive(Default)]
pub struct Prompt {
    /// The beginning that cannot be changed.
    fixed: String,
    /// What is shown in front of the line.
    pub label: String,
    /// Everything, with the fixed beginning.
    pub text: String,
    /// The same when it was opened.
    initial: String,
    /// The same without what was proposed.
    typed: String,
    pub proposals: Vec<Proposal>,
    /// Where in the text a proposal begins.
    from: usize,
    pub chosen: Option<usize>,
    /// Which of the older lines this is.
    recalled: Option<usize>,
}

impl Prompt {
    /// What can be changed.
    fn line(&self) -> &str {
        &self.text[self.fixed.len()..]
    }

    pub fn is_empty(&self) -> bool {
        self.line().is_empty()
    }

    pub fn is_unchanged(&self) -> bool {
        self.text == self.initial
    }
}

pub enum Form {
    /// Key, what it means, and the answer.
    Choice(Vec<(char, String, String)>),
    Line { secret: bool, files: bool },
}

pub struct Ask {
    pub id: u64,
    /// The site that asks, or nothing if it is the browser.
    pub who: String,
    pub text: String,
    pub form: Form,
    /// Answer typed so far.
    pub line: String,
    /// Whether it does not wait until the user has finished typing into the page. Only for questions
    /// of the page itself, for which the page waits, too.
    pub at_once: bool,
    /// Since when it has been possible to answer, without any keys that are no answer.
    pub since: Option<Instant>,
    pub then: Replied,
}

pub fn choice(all: &[(char, &str, &str)]) -> Form {
    Form::Choice(all.iter().map(|(k, t, a)| (*k, t.to_string(), a.to_string())).collect())
}

/// Names of permissions, and the switches that answer them.
fn permission(kind: &str) -> (&'static str, &'static [&'static str]) {
    match kind {
        "camera" => ("use the camera", &["camera"]),
        "microphone" => ("use the microphone", &["microphone"]),
        "camera+microphone" => ("use the camera and the microphone", &["camera", "microphone"]),
        "location" => ("know where you are", &["location"]),
        "notifications" => ("show notifications", &[]),
        "screen" => ("see the screen", &[]),
        "pointer" => ("hide the mouse pointer and follow its movement", &[]),
        "clipboard" => ("read and change the clipboard", &[]),
        "fonts" => ("read the fonts of this computer", &[]),
        "files" => ("change this file or folder", &[]),
        _ => ("do something that needs a permission", &[]),
    }
}

impl App {
    // ---- Questions ----

    fn current_ask(&self, window: WindowId) -> Option<&Ask> {
        let w = self.windows.get(&window)?;
        w.asks.front().or_else(|| self.tabs.get(&w.current)?.asks.front())
    }

    pub fn current_ask_mut(&mut self, window: WindowId) -> Option<&mut Ask> {
        let w = self.windows.get_mut(&window)?;
        if w.asks.is_empty() { self.tabs.get_mut(&w.current)?.asks.front_mut() } else { w.asks.front_mut() }
    }

    /// The question that the line is for now.
    pub fn visible_ask(&self, window: WindowId) -> Option<&Ask> {
        if self.windows.get(&window)?.prompt.is_some() { None } else { self.current_ask(window) }
    }

    /// The same, if keys are meant for it. While somebody types into the page or chooses a hint, they
    /// are not: a page could otherwise choose the moment of a question so that the next letter is the
    /// answer.
    pub fn active_ask(&self, window: WindowId) -> Option<&Ask> {
        let w = self.windows.get(&window)?;
        let is_busy = matches!(w.mode, Mode::Insert | Mode::Pass) || w.hints.is_some() || (w.interrupted && w.asks.is_empty());
        self.visible_ask(window).filter(|a| a.at_once || !is_busy)
    }

    /// Whether the line for typing has the focus.
    pub fn is_typing(&self, window: WindowId) -> bool {
        self.windows.get(&window).is_some_and(|w| w.prompt.is_some()) || self.active_ask(window).is_some_and(|a| matches!(a.form, Form::Line { .. }))
    }

    /// Possible answers by key, if there is such a question.
    pub fn choices(&self, window: WindowId) -> Option<&[(char, String, String)]> {
        match &self.active_ask(window)?.form {
            Form::Choice(all) => Some(all),
            Form::Line { .. } => None,
        }
    }

    /// Asks in a window, or only while a tab is visible.
    pub fn ask(&mut self, place: Result<ViewId, WindowId>, who: &str, text: &str, form: Form, initial: &str, then: impl FnOnce(&mut App, Option<String>) + 'static) {
        let id = self.number();
        let ask = Ask { id, who: who.into(), text: text.into(), form, line: initial.into(), at_once: false, since: None, then: Box::new(then) };
        let asks = match place {
            Ok(view) => self.tabs.get_mut(&view).map(|t| &mut t.asks),
            Err(window) => self.windows.get_mut(&window).map(|w| &mut w.asks),
        };
        match asks {
            // A page that asks all the time.
            Some(asks) if asks.len() < 20 => asks.push_back(ask),
            _ => (ask.then)(self, None),
        }
    }

    /// Ends the visible question.
    pub fn answer(&mut self, window: WindowId, answer: Option<String>) {
        let Some(w) = self.windows.get_mut(&window) else { return };
        let ask = if w.asks.is_empty() { self.tabs.get_mut(&w.current).and_then(|t| t.asks.pop_front()) } else { w.asks.pop_front() };
        if let Some(ask) = ask {
            (ask.then)(self, answer);
        }
        self.focus_page(window);
    }

    pub fn choose(&mut self, window: WindowId, key: Key) {
        let Some(ask) = self.active_ask(window) else { return };
        let Some(since) = ask.since else { return };
        let Form::Choice(all) = &ask.form else { return };
        let answer = match key.name {
            Name::Escape => Some(None),
            // Only where nothing can go wrong.
            Name::Return if all.len() == 1 => Some(Some(all[0].2.clone())),
            Name::Char(c) => all.iter().find(|(k, ..)| *k == c).map(|(.., answer)| Some(answer.clone())),
            _ => None,
        };
        match answer.filter(|_| since.elapsed() >= GRACE) {
            Some(answer) => self.answer(window, answer),
            // Somebody is typing something else.
            None => {
                if let Some(ask) = self.current_ask_mut(window) {
                    ask.since = Some(Instant::now());
                }
            }
        }
    }

    /// Who is behind a question that has come from a page. Never nothing, as this is how the
    /// browser's own questions look.
    fn who(&self, view: ViewId, url: &str) -> String {
        guard::origin(url.strip_prefix("blob:").unwrap_or(url)).unwrap_or_else(|| {
            let page = self.tabs.get(&view).and_then(|t| guard::origin(&t.url));
            format!("a page without an address of its own{}", page.map_or(String::new(), |p| format!(", in {p}")))
        })
    }

    pub fn ask_question(&mut self, id: u64, view: ViewId, kind: Kind, text: &str, details: &str) {
        let reply = move |app: &mut App, answer: Option<String>| app.backend.answer(id, answer.as_deref());
        match kind {
            Kind::Alert | Kind::Confirm | Kind::Prompt => {
                let (origin, initial) = details.split_once('\n').unwrap_or((details, ""));
                let form = match kind {
                    Kind::Alert => choice(&[('o', "OK", "")]),
                    Kind::Confirm => choice(&[('y', "yes", ""), ('n', "no", "no")]),
                    _ => Form::Line { secret: false, files: false },
                };
                let text = if text.is_empty() { "(nothing)" } else { text };
                self.ask(Ok(view), &self.who(view, origin), text, form, initial, move |app, answer| {
                    reply(app, answer.filter(|a| kind == Kind::Prompt || a != "no"));
                });
                if let Some(ask) = self.tabs.get_mut(&view).and_then(|t| t.asks.back_mut()) {
                    ask.at_once = true;
                }
            }
            Kind::Permission(kind) => self.ask_permission(id, view, kind, text),
            Kind::Certificate { overridable: false } => {
                // For the page itself, loading has failed, which is reported as well.
                self.error(format!("{}: {details}", guard::origin(text).unwrap_or_else(|| text.into())));
            }
            Kind::Certificate { .. } => {
                let text = format!("This server cannot prove that it is {}: {details}. Someone could be reading and changing everything. Go on, until the browser ends?", guard::site(text));
                self.ask(Ok(view), "", &text, choice(&[('n', "no", "no"), ('Y', "yes, I know what I am doing", "")]), "", move |app, answer| {
                    reply(app, answer.filter(|a| a != "no"));
                });
            }
            Kind::Files { several, directory, new } => self.ask_files(id, view, several, directory, new, text),
            Kind::Login { proxy } => {
                let from = if proxy { format!("the proxy {text}") } else { self.who(view, text) };
                let first = if details.is_empty() { "user name".to_string() } else { format!("\"{details}\" - user name") };
                let line = |secret| Form::Line { secret, files: false };
                self.ask(Ok(view), &from.clone(), &first, line(false), "", move |app, user| {
                    let Some(user) = user else { return reply(app, None) };
                    app.ask(Ok(view), &from, &format!("password of {user}"), line(true), "", move |app, password| {
                        reply(app, password.map(|p| format!("{user}\n{p}")));
                    });
                    // It has to be the next one.
                    if let Some(asks) = app.tabs.get_mut(&view).map(|t| &mut t.asks)
                        && let Some(last) = asks.pop_back()
                    {
                        asks.push_front(last);
                    }
                });
            }
        }
    }

    fn ask_permission(&mut self, id: u64, view: ViewId, kind: &'static str, text: &str) {
        let (origin, file) = text.split_once('\n').unwrap_or((text, ""));
        let (what, names) = permission(kind);
        let host = browser_core::host::of_url(origin).unwrap_or("").to_string();
        let values: Vec<String> = names.iter().map(|n| self.guard.engine.store().switch(n, &host).value.to_string()).collect();
        if values.iter().any(|v| v == "block") {
            return self.backend.answer(id, None);
        }
        if !values.is_empty() && values.iter().all(|v| v == "allow") {
            return self.backend.answer(id, Some(""));
        }
        let mut all = vec![('y', "yes", ""), ('n', "no", "no")];
        if !names.is_empty() {
            // What lasts longer also takes more than one letter.
            all.extend([('A', "always", "allow"), ('N', "never", "block")]);
        }
        let question = format!("May this site {what}?{}{file}", if file.is_empty() { "" } else { " " });
        self.ask(Ok(view), &self.who(view, origin), &question, choice(&all), "", move |app, answer| {
            let answer = answer.unwrap_or("no".into());
            if matches!(answer.as_str(), "allow" | "block") {
                let changes: Vec<Change> = names.iter().map(|n| Change::new("switch", format!("{n}: {host}"), answer.as_str())).collect();
                if let Err(e) = app.guard.engine.apply(&changes) {
                    app.error(e);
                }
                app.changed_by_user();
            }
            app.backend.answer(id, (answer != "no" && answer != "block").then_some(""));
        });
    }

    fn ask_files(&mut self, id: u64, view: ViewId, several: bool, directory: bool, new: bool, accepted: &str) {
        let picker = self.set("file-picker");
        if !picker.is_empty() && !new {
            let environment = vec![
                ("BROWSER_FILES".into(), if directory { "directory" } else if several { "several" } else { "one" }.to_string()),
                ("BROWSER_FILE_TYPES".into(), accepted.replace('\n', " ")),
            ];
            return self.spawn(view, picker.to_string().as_str(), environment, Vec::new(), move |app, result| match result {
                Ok(paths) if !paths.trim_ascii().is_empty() => {
                    let paths = String::from_utf8_lossy(&paths);
                    let paths: Vec<&str> = paths.lines().filter(|p| !p.is_empty()).take(if several { usize::MAX } else { 1 }).collect();
                    app.backend.answer(id, Some(&paths.join("\n")));
                }
                _ => app.backend.answer(id, None),
            });
        }
        let what = match (new, directory, several) {
            (true, ..) => "name for a new file",
            (_, true, _) => "folder to upload, with everything in it",
            (_, _, true) => "files to upload, separated by spaces",
            _ => "file to upload",
        };
        // The engine does not say which part of the page it is.
        let page = self.tabs.get(&view).map_or(String::new(), |t| t.url.clone());
        let who = format!("{}, or another site that is a part of the page", self.who(view, &page));
        self.ask(Ok(view), &who, what, Form::Line { secret: false, files: true }, "", move |app, answer| {
            let Some(answer) = answer.filter(|a| !a.trim().is_empty()) else { return app.backend.answer(id, None) };
            // One path can contain spaces, unless there are quotes.
            let whole = crate::config::resolve(&answer, None);
            let paths = match crate::language::words(&answer) {
                Ok(words) if !whole.exists() && !new => words.iter().map(|w| crate::config::resolve(&w.expand(&|_| None), None)).collect(),
                _ => vec![whole],
            };
            let absolute: Vec<String> = paths.iter().filter_map(|p| std::path::absolute(p).ok()).map(|p| p.display().to_string()).collect();
            if let Some(missing) = absolute.iter().find(|p| !new && !Path::new(p).exists()) {
                app.error(format!("{missing}: no such file"));
                return app.backend.answer(id, None);
            }
            app.backend.answer(id, Some(&absolute.join("\n")));
        });
    }

    /// Whether to use an address without encryption.
    pub fn ask_insecure(&mut self, view: ViewId, url: String, is_form: bool) {
        let host = browser_core::host::of_url(&url).unwrap_or("").to_string();
        let (text, form) = if is_form {
            (format!("What you have entered would be sent to {host} without encryption. Send it?"), choice(&[('y', "yes, this time", "once"), ('n', "no", "no")]))
        } else {
            let all = choice(&[('y', "yes, until the browser ends", "once"), ('A', "always", "always"), ('n', "no", "no")]);
            (format!("{host} cannot be reached with encryption. Go on without? Others can then read and change everything."), all)
        };
        self.ask(Ok(view), "", &text, form, "", move |app, answer| {
            match answer.as_deref() {
                Some("once") => app.guard.allow_insecure(&url),
                Some("always") => {
                    if let Err(e) = app.guard.engine.apply(&[Change::new("switch", format!("allow-http: {host}"), "true")]) {
                        return app.error(e);
                    }
                    app.changed_by_user();
                }
                _ => return,
            }
            if is_form {
                app.message("Please send the form again.");
            } else {
                app.load(view, &url);
            }
        });
    }

    // ---- Typing ----

    pub fn open_prompt(&mut self, window: WindowId, fixed: &str, label: Option<&str>, text: &str) {
        self.stop_hints(window);
        let Some(w) = self.windows.get_mut(&window) else { return };
        w.message = None;
        w.typed.clear();
        let whole = format!("{fixed}{text}");
        let label = label.map_or_else(|| format!(":{fixed}"), str::to_string);
        w.prompt = Some(Prompt { fixed: fixed.into(), label, initial: whole.clone(), typed: whole.clone(), text: whole, ..Prompt::default() });
        self.show_line(window);
        self.propose(window);
    }

    fn show_line(&self, window: WindowId) {
        if let Some(p) = self.windows.get(&window).and_then(|w| w.prompt.as_ref()) {
            self.backend.set_input(window, p.line(), None, 0);
        }
    }

    pub fn close_prompt(&mut self, window: WindowId) {
        if let Some(w) = self.windows.get_mut(&window)
            && w.prompt.take().is_some()
        {
            self.focus_page(window);
        }
    }

    pub fn focus_page(&mut self, window: WindowId) {
        if let Some(w) = self.windows.get(&window)
            && !self.is_typing(window)
        {
            self.backend.focus(w.current);
        }
    }

    /// A key that did not come from the keyboard.
    pub fn type_key(&mut self, window: WindowId, key: Key) {
        if self.key(window, key) {
            return;
        }
        if !self.is_typing(window) {
            if let Some(view) = self.windows.get(&window).map(|w| w.current) {
                self.backend.press(view, &key);
            }
            return;
        }
        if let Name::Char(c) = key.name {
            let line = self.backend.insert(window, &c.to_string());
            self.input(window, line);
        }
    }

    pub fn edit_line(&mut self, window: WindowId, action: &str, select: bool, spaces: bool) -> Result<(), String> {
        if !commands::LINE.contains(&action) {
            return Err(format!("unknown action \"{action}\""));
        }
        if !self.is_typing(window) {
            return Err("nothing is being typed".into());
        }
        if action.starts_with("paste") && action != "paste-deleted" {
            let text = self.backend.clipboard(action == "paste-primary");
            return self.paste(window, self.backend.cursor(window), &text);
        }
        // Nothing to do is no mistake, but something else can be done instead.
        let line = self.backend.edit_line(window, action, select, spaces).ok_or_else(String::new)?;
        self.input(window, line);
        Ok(())
    }

    /// The text of the line has changed, as far as it can be.
    pub fn input(&mut self, window: WindowId, text: String) {
        let Some(w) = self.windows.get_mut(&window) else { return };
        if let Some(p) = &mut w.prompt {
            if p.line() == text {
                return;
            }
            let text = format!("{}{text}", p.fixed);
            p.typed = text.clone();
            p.text = text;
            p.chosen = None;
            self.propose(window);
        } else if let Some(ask) = self.current_ask_mut(window) {
            ask.line = text;
        }
    }

    /// Something that was copied is about to be put into the line, at this byte. Pages can choose what
    /// that is, also if the user has selected something else.
    pub fn paste(&mut self, window: WindowId, at: usize, text: &str) -> Result<(), String> {
        let w = self.windows.get(&window).filter(|_| !text.trim().is_empty()).ok_or_else(String::new)?;
        let plain = text.trim_end_matches(['\n', '\r']).replace(char::is_control, " ");
        let text = match &w.prompt {
            None => plain,
            Some(p) => match language::value(p.text.get(..p.fixed.len() + at).unwrap_or(&p.text), text, &self.config.aliases) {
                Some(value) => value,
                None if self.config.settings.is("prompt.paste-commands") => plain,
                None => return Err("Only values can be pasted, such as addresses, and no commands, options or scripts, as pages can change what is copied. The setting prompt.paste-commands allows it".into()),
            },
        };
        let line = self.backend.insert(window, &text);
        self.input(window, line);
        Ok(())
    }

    pub fn accept(&mut self, window: WindowId) {
        let Some(w) = self.windows.get_mut(&window) else { return };
        if w.prompt.is_none() {
            // A question can appear right before somebody presses Return in the page.
            let is_ready = |a: &&Ask| matches!(a.form, Form::Line { .. }) && a.since.is_some_and(|s| s.elapsed() >= GRACE);
            if let Some(ask) = self.active_ask(window).filter(is_ready) {
                let line = ask.line.clone();
                self.answer(window, Some(line));
            }
            return;
        }
        let line = w.prompt.take().map(|p| p.text.trim().to_string()).unwrap_or_default();
        self.focus_page(window);
        if line.is_empty() {
            return;
        }
        if !w_is_private(self, window) {
            self.lines.retain(|l| *l != line);
            self.lines.push(line.clone());
        }
        self.run(window, &line, None);
    }

    /// Brings back an older line, or a newer one again.
    pub fn recall(&mut self, window: WindowId, older: bool) {
        let Some(p) = self.windows.get_mut(&window).and_then(|w| w.prompt.as_mut()) else { return };
        // Only lines that begin like what was typed.
        let fits: Vec<usize> = (0..self.lines.len()).filter(|i| self.lines[*i].starts_with(p.typed.trim_end()) && self.lines[*i].starts_with(&p.fixed)).collect();
        let next = match (p.recalled, older) {
            (None, true) => fits.last().copied(),
            (Some(now), true) => fits.iter().rev().copied().find(|i| *i < now).or(Some(now)),
            (Some(now), false) => fits.iter().copied().find(|i| *i > now),
            (None, false) => None,
        };
        p.recalled = next;
        p.text = next.map_or(p.typed.clone(), |i| self.lines[i].clone());
        p.chosen = None;
        self.show_line(window);
        self.propose(window);
    }

    /// Goes through the proposals.
    pub fn complete(&mut self, window: WindowId, step: i32) {
        let Some(w) = self.windows.get_mut(&window) else { return };
        let Some(p) = &mut w.prompt else {
            return self.complete_file(window);
        };
        let n = p.proposals.len() as i32;
        if n == 0 {
            return;
        }
        // One more place, for what was typed.
        let now = p.chosen.map_or(0, |c| c as i32 + 1);
        let next = if step.abs() == 1 { (now + step).rem_euclid(n + 1) } else { (now + step).clamp(1, n) };
        p.chosen = (next > 0).then(|| next as usize - 1);
        p.text = match p.chosen {
            Some(i) => format!("{}{}", &p.typed[..p.from], p.proposals[i].text),
            None => p.typed.clone(),
        };
        self.show_line(window);
    }

    /// Takes a proposal that was clicked.
    pub fn take_proposal(&mut self, window: WindowId, i: usize) {
        let Some(p) = self.windows.get_mut(&window).and_then(|w| w.prompt.as_mut()) else { return };
        p.chosen = Some(i);
        if let Some(proposal) = p.proposals.get(i) {
            p.text = format!("{}{}", &p.typed[..p.from], proposal.text);
            self.accept(window);
        }
    }

    fn complete_file(&mut self, window: WindowId) {
        let Some(ask) = self.current_ask_mut(window).filter(|a| matches!(a.form, Form::Line { files: true, .. })) else { return };
        let all = files(&ask.line);
        let Some(first) = all.first() else { return };
        // As much as all of them have in common.
        let common = all.iter().fold(first.text.as_str(), |c, p| {
            let n = c.chars().zip(p.text.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum();
            &c[..n]
        });
        if common.len() > ask.line.len() {
            ask.line = common.into();
        }
        let line = ask.line.clone();
        self.backend.set_input(window, &line, None, 0);
        if all.len() > 1 {
            let names: Vec<&str> = all.iter().take(30).filter_map(|p| p.text.trim_end_matches('/').rsplit('/').next()).collect();
            self.message(names.join("  "));
        }
    }

    // ---- Proposals ----

    fn propose(&mut self, window: WindowId) {
        let Some(text) = self.windows.get(&window).and_then(|w| w.prompt.as_ref()).map(|p| p.typed.clone()) else { return };
        let (from, proposals) = self.proposals(window, &text);
        if let Some(p) = self.windows.get_mut(&window).and_then(|w| w.prompt.as_mut()) {
            p.from = from;
            p.proposals = if from < p.fixed.len() { Vec::new() } else { proposals };
        }
    }

    /// What can follow, and where it begins.
    pub fn proposals(&self, window: WindowId, text: &str) -> (usize, Vec<Proposal>) {
        // Only the last of several commands.
        let start = language::last_command(text);
        let start = start + text[start..].len() - text[start..].trim_start().len();
        let line = &text[start..];
        let Some((name, rest)) = line.split_once(' ') else {
            let mut all: Vec<Proposal> = commands::ALL.iter().map(|d| Proposal { text: d.name.into(), more: d.summary() }).collect();
            all.extend(self.config.aliases.iter().map(|(n, c)| Proposal { text: n.clone(), more: c.clone() }));
            return (start, ranked(all, line, |p| (&p.text, "")));
        };
        // An alias can contain the beginning of the arguments.
        let whole = self.config.aliases.get(name).map(|a| format!("{a} {rest}"));
        let (name, all) = match &whole {
            Some(w) => w.split_once(' ').unwrap_or((w, "")),
            None => (name, rest),
        };
        let Some(d) = commands::find(name) else { return (text.len(), Vec::new()) };
        let at = |part: &str| text.len() - part.len();

        // Options, and then arguments one by one.
        let mut arguments = d.arguments.iter();
        let mut words: Vec<&str> = Vec::new();
        let mut left = all;
        loop {
            left = left.trim_start();
            if left.starts_with('-') && !left[1..].starts_with(|c: char| c.is_ascii_digit()) {
                match left.split_once(' ') {
                    Some((_, more)) => left = more,
                    None => {
                        let options = d.options.iter().map(|o| Proposal {
                            text: format!("--{}{}", o.name, if o.value.is_some() { "=" } else { "" }),
                            more: o.value.map_or(String::new(), |v| v.into()),
                        });
                        return (at(left), ranked(options.collect(), left, |p| (&p.text, "")));
                    }
                }
                continue;
            }
            let Some(argument) = arguments.next() else { break };
            match left.split_once(' ') {
                Some((word, more)) => {
                    words.push(word);
                    left = more;
                }
                None => return (at(left), self.values(window, d.name, argument.hint, &words, left)),
            }
        }
        match d.rest {
            Rest::Text { hint, .. } => (at(left), self.values(window, d.name, hint, &words, left)),
            // Another command.
            Rest::Line { .. } if d.name != "hint" => {
                let (from, all) = self.proposals(window, left);
                (at(left) + from, all)
            }
            Rest::Line { .. } => (at(left), ranked(plain(commands::HINT_ACTIONS), left, |p| (&p.text, ""))),
            _ => (text.len(), Vec::new()),
        }
    }

    fn values(&self, window: WindowId, command: &str, hint: Hint, before: &[&str], typed: &str) -> Vec<Proposal> {
        let by_text = |all: Vec<Proposal>| ranked(all, typed, |p| (&p.text, ""));
        let both = |all: Vec<Proposal>| ranked(all, typed, |p| (&p.text, &p.more));
        match hint {
            Hint::Nothing => Vec::new(),
            Hint::OneOf(all) => by_text(plain(all)),
            Hint::Topic => {
                let all = commands::ALL.iter().map(|d| (d.name.to_string(), d.summary()));
                let settings = browser_manual::find("settings").into_iter().flat_map(|p| p.entries()).map(|e| (e.name.to_string(), e.summary(1)));
                let switches = browser_manual::find("sites").into_iter().flat_map(|p| p.entries()).map(|e| (e.name.to_string(), e.summary(1)));
                let pages = browser_manual::pages().iter().map(|p| (p.topic(), p.about.clone()));
                by_text(all.chain(settings).chain(switches).chain(pages).map(|(name, more)| Proposal { text: name, more }).collect())
            }
            Hint::Mode => by_text(plain(&["normal", "insert", "pass"])),
            Hint::Setting => {
                let s = &self.config.settings;
                let about = |n: &str| {
                    let what = settings::find(n).and_then(|d| d.help()).map_or(String::new(), |e| e.summary(1));
                    format!("{}  {what}", shorten(&s.shown(n), 20))
                };
                by_text(s.names().into_iter().map(|n| Proposal { more: about(&n), text: n }).collect())
            }
            Hint::Group => by_text(self.config.settings.family("hint.").into_keys().map(|n| Proposal { text: n, more: String::new() }).collect()),
            Hint::Switch => {
                let host = self.tab(window).and_then(|t| browser_core::host::of_url(&t.url)).unwrap_or("").to_string();
                let store = self.guard.engine.store();
                by_text(switches::DEFINITIONS.iter().map(|d| Proposal { text: d.name.into(), more: store.switch(d.name, &host).value.to_string() }).collect())
            }
            Hint::Value if command == "site" => match switches::definition(before.first().unwrap_or(&"")).map(|d| d.kind) {
                Some(switches::Kind::OneOf(all)) => by_text(plain(&[all, &["default", "toggle"]].concat())),
                Some(switches::Kind::Bool) => by_text(plain(&["true", "false", "default", "toggle"])),
                _ => Vec::new(),
            },
            Hint::Value => {
                let name = before.first().unwrap_or(&"");
                let Some(d) = settings::find(name) else { return Vec::new() };
                let mut all = match d.kind {
                    settings::Kind::Bool => plain(&["true", "false"]),
                    settings::Kind::OneOf(all) => plain(all),
                    _ => Vec::new(),
                };
                let now = if d.kind == settings::Kind::Secret { "" } else { self.config.settings.get(name) };
                match all.iter_mut().find(|p| p.text == now) {
                    Some(p) => p.more = "now".into(),
                    None if !now.is_empty() => {
                        let accepts = d.help().and_then(|e| e.paragraph(0)).unwrap_or_default();
                        all.insert(0, Proposal { text: now.into(), more: format!("now. {accepts}") });
                    }
                    None => {}
                }
                by_text(all)
            }
            Hint::Tab => {
                let Some(w) = self.windows.get(&window) else { return Vec::new() };
                both(w.tabs.iter().enumerate().filter_map(|(i, v)| {
                    let t = self.tabs.get(v)?;
                    Some(Proposal { text: (i + 1).to_string(), more: format!("{}  {}", t.name(), t.address()) })
                }).collect())
            }
            Hint::Bookmark => both(self.bookmarks()),
            Hint::Address => {
                let mut all = self.bookmarks();
                let is_private = w_is_private(self, window);
                let tabs = self.tabs.values().filter(|t| t.private == is_private && !t.address().is_empty());
                let open = tabs.map(|t| (t.address(), t.title.clone()));
                let visited = self.visited.iter().rev().filter(|_| !is_private).map(|(_, u, t)| (u.as_str(), t.clone()));
                for (text, more) in open.chain(visited).filter_map(|(u, t)| Some((language::address(u)?, t))) {
                    if !all.iter().any(|p| p.text == text) {
                        all.push(Proposal { text, more });
                    }
                }
                let mut found = both(all);
                // Names of search engines, while it can be one.
                if !typed.contains(' ') && !typed.is_empty() {
                    let engines = self.config.settings.family("search.").into_iter().filter(|(n, _)| n.starts_with(typed) && n != typed);
                    found.splice(0..0, engines.map(|(n, u)| Proposal { text: format!("{n} "), more: u }));
                }
                found
            }
            // These names can be from elsewhere, and there is no way to write them here.
            Hint::File => files(typed).into_iter().filter(|p| language::is_harmless(&p.text)).collect(),
        }
    }

    fn bookmarks(&self) -> Vec<Proposal> {
        let all = bookmarks::list(&self.guard.engine.store());
        all.into_iter().filter_map(|b| Some(Proposal { text: language::address(&b.url?)?, more: b.title })).collect()
    }

    pub fn visit(&mut self, url: &str, title: &str) {
        if !is_web(url) || title.contains('\n') {
            return;
        }
        match self.visited.iter().rposition(|(_, u, _)| u == url) {
            Some(i) => {
                let (_, url, old) = self.visited.remove(i);
                self.visited.push((super::now(), url, if title.is_empty() { old } else { title.into() }));
            }
            None => self.visited.push((super::now(), url.into(), title.into())),
        }
        if self.visited.len() > 5000 {
            self.visited.remove(0);
        }
    }
}

fn w_is_private(app: &App, window: WindowId) -> bool {
    app.windows.get(&window).is_some_and(|w| w.private)
}

fn plain(all: &[&str]) -> Vec<Proposal> {
    all.iter().map(|t| Proposal { text: t.to_string(), more: String::new() }).collect()
}

/// Those that contain all words, and first those that begin with the text.
fn ranked(all: Vec<Proposal>, typed: &str, key: impl Fn(&Proposal) -> (&str, &str)) -> Vec<Proposal> {
    let typed = typed.to_lowercase();
    let words: Vec<&str> = typed.split_whitespace().collect();
    let mut found: Vec<(usize, Proposal)> = all
        .into_iter()
        .filter_map(|p| {
            let (text, more) = key(&p);
            let (text, more) = (text.to_lowercase(), more.to_lowercase());
            if !words.iter().all(|w| text.contains(w) || more.contains(w)) {
                return None;
            }
            // Addresses begin after what is always the same.
            let short = ["https://www.", "http://www.", "https://", "http://"].iter().find_map(|s| text.strip_prefix(s)).unwrap_or(&text);
            let rank = match typed.trim() {
                "" => 0,
                t if text.starts_with(t) || short.starts_with(t) => 0,
                t if short.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(t)) => 1,
                _ => 2,
            };
            Some((rank, p))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, p)| p).take(200).collect()
}

fn files(typed: &str) -> Vec<Proposal> {
    let (directory, name) = typed.rsplit_once('/').map_or(("", typed), |(d, n)| (&typed[..d.len() + 1], n));
    let Ok(all) = std::fs::read_dir(crate::config::resolve(if directory.is_empty() { "." } else { directory }, None)) else { return Vec::new() };
    let mut found: Vec<Proposal> = all
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().into_string().ok()?;
            let fits = file.starts_with(name) && (name.starts_with('.') || !file.starts_with('.'));
            let end = if e.path().is_dir() { "/" } else { "" };
            fits.then(|| Proposal { text: format!("{directory}{file}{end}"), more: String::new() })
        })
        .collect();
    found.sort_by(|a, b| a.text.cmp(&b.text));
    found
}
