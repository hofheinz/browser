//! What happens inside of pages: hints, scrolling, forms, text fields.

use super::App;
use crate::backend::{Frame, ViewId, WindowId};
use crate::commands;
use crate::forms;
use crate::guard;
use crate::keys::{Key, Name};
use crate::language;
use crate::settings;
use serde_json::{Map, Value, json};
use std::rc::Rc;
use std::time::Duration;

pub struct Label {
    frame: usize,
    /// Place in the list of the frame.
    index: usize,
    text: String,
    url: String,
    is_editable: bool,
}

/// A form that is being filled in.
pub struct Filling {
    id: u64,
    all: Option<u64>,
    done: Option<u64>,
}

pub struct Hints {
    view: ViewId,
    frames: Rc<Vec<Frame>>,
    action: String,
    rapid: bool,
    labels: Vec<Label>,
    typed: String,
    /// Two sets of hints can follow each other before the first one has found anything.
    id: u64,
}

impl Hints {
    pub fn typed(&self) -> &str {
        &self.typed
    }
}

/// Short labels that are not the beginning of others.
fn labels(n: usize, letters: &str) -> Vec<String> {
    let letters: Vec<char> = letters.chars().collect();
    let base = letters.len().max(2);
    // Some short ones, as far as enough beginnings are left for the long ones.
    let mut long = 1;
    while base.pow(long) < n {
        long += 1;
    }
    let all = base.pow(long);
    let short = if long == 1 { 0 } else { (all - n) / (base - 1) };
    let write = |mut i: usize, size: u32| {
        let mut text = Vec::new();
        for _ in 0..size {
            text.push(letters[i % base]);
            i /= base;
        }
        text.reverse();
        text.into_iter().collect::<String>()
    };
    (0..n).map(|i| if i < short { write(i, long - 1) } else { write(short * base + (i - short), long) }).collect()
}

fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// The result of a script.
pub fn read(result: Option<String>) -> Value {
    result.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or_default()
}

type Placed = Box<dyn FnOnce(&mut App, Option<(f64, f64)>)>;

impl App {
    // ---- Hints ----

    pub fn stop_hints(&mut self, window: WindowId) {
        let Some(h) = self.windows.get_mut(&window).and_then(|w| w.hints.take()) else { return };
        for frame in 0..h.frames.len() {
            self.ask_page(h.view, frame, "br.clear()", |_, _| {});
        }
    }

    pub fn start_hints(&mut self, window: WindowId, group: &str, action: &str, rapid: bool) -> Result<(), String> {
        let group = if group.is_empty() { "all" } else { group };
        let selector = self.config.settings.family("hint.").remove(group).ok_or_else(|| format!("there is no setting hint.{group}"))?;
        let first = action.split(' ').next().unwrap_or("");
        let action = match first {
            "" => "follow",
            a if commands::HINT_ACTIONS.contains(&a) && action == a => action,
            _ => {
                // Commands have to be right before something is chosen.
                language::parse(action, &self.config.aliases)?;
                action
            }
        };
        self.stop_hints(window);
        let view = self.current(window).ok_or("there is no page")?;
        self.backend.focus(view);
        let id = self.number();
        let frames = Rc::new(self.backend.frames(view));
        let n = frames.len();
        let hints = Hints { view, frames, action: action.into(), rapid, labels: Vec::new(), typed: String::new(), id };
        self.windows.get_mut(&window).expect("there is a page").hints = Some(hints);
        self.ask_frames(view, n, &format!("br.hints({})", json!(selector)), move |app, found| app.hints_found(window, id, found));
        Ok(())
    }

    fn hints_found(&mut self, window: WindowId, id: u64, found: Vec<Option<String>>) {
        let letters = self.set("hint.letters").to_string();
        let (capitals, style, typed) = (self.config.settings.is("hint.capitals"), self.set("hint.style").to_string(), self.set("hint.typed-style").to_string());
        let Some(h) = self.windows.get_mut(&window).and_then(|w| w.hints.as_mut()).filter(|h| h.id == id) else { return };
        for (frame, result) in found.into_iter().enumerate() {
            let Value::Array(all) = read(result) else { continue };
            h.labels.extend(all.iter().enumerate().map(|(index, v)| Label { frame, index, text: String::new(), url: text(&v[0]), is_editable: v[1] == true }));
        }
        if h.labels.is_empty() {
            self.stop_hints(window);
            return self.message("There is nothing to choose here.");
        }
        let names = labels(h.labels.len(), &letters);
        let mut frames: Vec<Vec<String>> = vec![Vec::new(); h.frames.len()];
        for (label, name) in h.labels.iter_mut().zip(names) {
            frames[label.frame].push(if capitals { name.to_uppercase() } else { name.clone() });
            label.text = name;
        }
        let view = h.view;
        for (frame, names) in frames.iter().enumerate().filter(|(_, n)| !n.is_empty()) {
            self.ask_page(view, frame, &format!("br.label({}, {}, {})", json!(names), json!(style), json!(typed)), |_, _| {});
        }
    }

    pub fn hint_key(&mut self, window: WindowId, key: Key) {
        let Some(h) = self.windows.get_mut(&window).and_then(|w| w.hints.as_mut()) else { return };
        match key.name {
            Name::Backspace => drop(h.typed.pop()),
            Name::Char(c) if !key.ctrl && !key.alt => h.typed.extend(c.to_lowercase()),
            _ => return,
        }
        let fitting: Vec<usize> = (0..h.labels.len()).filter(|i| h.labels[*i].text.to_lowercase().starts_with(&h.typed)).collect();
        if h.labels.is_empty() {
            // They are not there yet.
            return;
        }
        match fitting[..] {
            [] => drop(h.typed.pop()),
            [i] if h.labels[i].text.to_lowercase() == h.typed => return self.chosen(window, i),
            _ => {}
        }
        let (view, n, typed) = (h.view, h.frames.len(), h.typed.clone());
        for frame in 0..n {
            self.ask_page(view, frame, &format!("br.typed({})", json!(typed)), |_, _| {});
        }
    }

    fn chosen(&mut self, window: WindowId, i: usize) {
        let Some(h) = self.windows.get_mut(&window).and_then(|w| w.hints.as_mut()) else { return };
        let (view, rapid, action, frames) = (h.view, h.rapid, h.action.clone(), h.frames.clone());
        let Label { frame, index, url, is_editable, .. } = &h.labels[i];
        let (frame, index, url, is_editable) = (*frame, *index, url.clone(), *is_editable);
        h.typed.clear();
        if rapid {
            self.ask_page(view, frame, "br.typed('')", |_, _| {});
            self.act_on(window, view, &frames, frame, index, &url, is_editable, &action);
            return;
        }
        // The labels would be in the way of a click. So they go first, but what was found stays.
        for other in 0..frames.len() {
            self.ask_page(view, other, "br.label([], '', '')", |_, _| {});
        }
        self.act_on(window, view, &frames, frame, index, &url, is_editable, &action);
        if let Some(w) = self.windows.get_mut(&window) {
            w.hints = None;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn act_on(&mut self, window: WindowId, view: ViewId, frames: &Rc<Vec<Frame>>, frame: usize, index: usize, url: &str, is_editable: bool, action: &str) {
        let needs_link = matches!(action, "tab" | "background" | "window" | "private" | "yank" | "download" | "prompt") || action.contains("{link}");
        let url = match language::address(url) {
            Some(url) => url,
            None if needs_link => return self.message("This has no address."),
            None => String::new(),
        };
        let url = url.as_str();
        let result = match action {
            "follow" if is_editable => {
                self.focus_field(window, view, frame, &format!("br.focus({index})"));
                Ok(())
            }
            "follow" => {
                // As if with the mouse where possible, because pages notice the difference.
                self.place(view, frames, frame, index, move |app, place| match place {
                    Some((x, y)) => app.backend.click(view, x, y),
                    None => app.ask_page(view, frame, &format!("br.activate({index})"), |_, _| {}),
                });
                Ok(())
            }
            "focus" => {
                self.focus_field(window, view, frame, &format!("br.focus({index})"));
                Ok(())
            }
            "hover" => {
                self.place(view, frames, frame, index, move |app, place| {
                    if let Some((x, y)) = place {
                        app.backend.hover(view, x, y);
                    }
                });
                Ok(())
            }
            "tab" | "background" | "window" | "private" => self.open_link(window, view, url, action),
            "yank" => {
                self.backend.set_clipboard(false, url);
                self.message(format!("copied {url}"));
                Ok(())
            }
            "download" => {
                self.backend.fetch(view, url, "");
                Ok(())
            }
            "prompt" => {
                self.run_with(window, "prompt open {link}", None, &[("link", url.to_string())])
            }
            command => self.run_with(window, command, None, &[("link", url.to_string())]),
        };
        if let Err(e) = result {
            self.error(e);
        }
    }

    /// Follows a link in another tab or window.
    fn open_link(&mut self, window: WindowId, view: ViewId, url: &str, place: &str) -> Result<(), String> {
        // A link to another program, or to a script of the page, is not for a tab.
        if !guard::is_web(url) {
            return Err(format!("{url} cannot be opened in another tab"));
        }
        let (window, background) = match place {
            "window" | "private" => (self.open_window(place == "private" || self.windows[&window].private), false),
            _ => (window, place == "background"),
        };
        let new = self.open_tab(window, Some(view), background);
        self.load(new, url);
        Ok(())
    }

    /// Where something that was found is in the view.
    fn place(&mut self, view: ViewId, frames: &Rc<Vec<Frame>>, frame: usize, index: usize, then: impl FnOnce(&mut App, Option<(f64, f64)>) + 'static) {
        let frames = frames.clone();
        self.ask_page(view, frame, &format!("br.point({index})"), move |app, place| app.place_outside(view, &frames, frame, place, Box::new(then)));
    }

    /// Only the document around a frame knows where that is.
    fn place_outside(&mut self, view: ViewId, frames: &Rc<Vec<Frame>>, frame: usize, place: Option<String>, then: Placed) {
        let place = read(place);
        let (Some(x), Some(y)) = (place["x"].as_f64(), place["y"].as_f64()) else { return then(self, None) };
        if frame == 0 {
            return then(self, Some((x, y)));
        }
        let Frame { parent, place, .. } = frames[frame];
        let count = frames.iter().skip(1).filter(|f| f.parent == parent).count();
        let frames = frames.clone();
        self.ask_page(view, parent, &format!("br.within({place}, {count}, {x}, {y})"), move |app, place| app.place_outside(view, &frames, parent, place, then));
    }

    fn focus_field(&mut self, window: WindowId, view: ViewId, frame: usize, code: &str) {
        self.backend.focus(view);
        self.ask_page(view, frame, code, move |app, editable| {
            if read(editable) == true && app.windows.get(&window).is_some_and(|w| w.current == view) {
                app.set_mode(window, crate::keys::Mode::Insert);
            }
        });
    }

    pub fn focus_input(&mut self, window: WindowId, n: u32) -> Result<(), String> {
        let view = self.current(window).ok_or("there is no page")?;
        self.backend.frames(view);
        self.focus_field(window, view, 0, &format!("br.input({n})"));
        Ok(())
    }

    // ---- Scrolling ----

    pub fn scroll(&mut self, window: WindowId, place: &str, count: Option<u32>) -> Result<(), String> {
        let number = place.strip_suffix('%').unwrap_or(place);
        if !commands::SCROLL.contains(&place) && number.parse::<f64>().is_err() {
            return Err(format!("unknown place \"{place}\""));
        }
        let view = self.current(window).ok_or("there is no page")?;
        let (step, ms) = (self.config.settings.number("scroll.step"), self.config.settings.number("scroll.duration"));
        let code = |force: bool| format!("br.scroll({}, {}, {step}, {force}, {ms})", json!(place), json!(count));
        let n = self.backend.frames(view).len();
        if n < 2 {
            self.ask_page(view, 0, &code(true), |_, _| {});
            return Ok(());
        }
        // The frame with the cursor, and otherwise the page itself.
        let again = code(true);
        self.ask_frames(view, n, &code(false), move |app, done| {
            if !done.iter().any(|d| d.as_deref() == Some("true")) {
                app.ask_page(view, 0, &again, |_, _| {});
            }
        });
        Ok(())
    }

    // ---- Forms ----

    /// Finds the frame with the form that is meant, and passes on its number and address.
    fn find_form(&mut self, view: ViewId, then: impl FnOnce(&mut App, usize, String) + 'static) {
        let frames = self.backend.frames(view);
        self.ask_frames(view, frames.len(), "br.form()", move |app, found| {
            let found: Vec<Value> = found.into_iter().map(read).collect();
            let score = |v: &Value| (v["focus"] == true, v["password"] == true, v["fields"].as_u64().unwrap_or(0) > 0);
            let best = (0..found.len()).filter(|i| found[*i].is_object()).max_by_key(|i| (score(&found[*i]), std::cmp::Reverse(*i)));
            match best {
                Some(i) => then(app, i, frames[i].url.clone()),
                None => app.message("There is no form on this page."),
            }
        });
    }

    /// Whether the same document is still there. Numbers of frames are only valid until then.
    fn is_same_frame(&self, view: ViewId, frame: usize, url: &str) -> bool {
        self.tabs.contains_key(&view) && self.backend.frames(view).get(frame).is_some_and(|f| f.url == url)
    }

    /// What the programs for forms can know about the page. `url` is as the user wants it there.
    fn form_values(&self, url: &str, format: &str) -> Vec<(&'static str, String)> {
        let part = |name: &str| forms::part(url, name);
        let value = |name: &'static str| match name {
            "url" => (name, language::expand(self.set(format), &part)),
            _ => (name, part(name).unwrap_or_default()),
        };
        forms::ADDRESS.into_iter().map(value).chain([("page", url.to_string())]).collect()
    }

    fn run_for_form(&mut self, view: ViewId, command: &str, values: &[(&'static str, String)], input: String, then: impl FnOnce(&mut App, Result<Vec<u8>, String>) + 'static) {
        let environment = values.iter().map(|(n, v)| (format!("BROWSER_{}", n.to_uppercase()), v.clone())).collect();
        let command = self.set(command).to_string();
        self.spawn_with(view, &command, values, environment, (input + "\n").into_bytes(), then);
    }

    pub fn fill(&mut self, window: WindowId) -> Result<(), String> {
        let view = self.current(window).ok_or("there is no page")?;
        if self.set("form.query").is_empty() {
            return Err("the setting form.query is empty".into());
        }
        self.find_form(view, move |app, frame, url| {
            // A frame can have no address of its own. Then the page decides what is in it.
            let Some(origin) = guard::origin(&url) else { return app.error("This form does not belong to a site.") };
            let values = app.form_values(&url, "form.query.url");
            app.run_for_form(view, "form.query", &values, values[0].1.clone(), move |app, result| {
                let text = match result {
                    Ok(text) if text.trim_ascii().is_empty() => return app.message("Nothing was chosen."),
                    Ok(text) => text,
                    Err(e) => return app.error(e),
                };
                let record: Map<String, Value> = match serde_json::from_slice(&text) {
                    Ok(r) => r,
                    // Not what it is, as this is secret.
                    Err(e) => return app.error(format!("form.query has written something that is not a JSON object (line {}, column {})", e.line(), e.column())),
                };
                app.fill_checked(view, frame, url, origin, record);
            });
        });
        Ok(())
    }

    fn fill_checked(&mut self, view: ViewId, frame: usize, url: String, origin: String, record: Map<String, Value>) {
        let of = record.get("url").map(text).unwrap_or_default();
        let entry = guard::origin(&of).unwrap_or_else(|| of.clone());
        let same = forms::is_for(&of, &origin, self.set("form.check"));
        let names = forms::readable(self.set("form.fields"), settings::find("form.fields").map_or("", |d| d.default));
        let fields: Map<String, Value> = record.iter().filter(|(k, _)| forms::is_field(k, &names)).map(|(k, v)| (k.clone(), text(v).into())).collect();
        let entry_id = record.get("eid").map(text);
        let fill = move |app: &mut App| {
            if !app.is_same_frame(view, frame, &url) {
                return app.error("The page has changed in the meantime, so nothing was filled in.");
            }
            let id = app.number();
            app.filling = Some(Filling { id, all: None, done: None });
            let how = json!({"letters": app.config.settings.is("form.typing"), "delay": app.config.settings.number("form.delay") as u64, "names": names});
            app.ask_page(view, frame, &format!("br.fill({}, {id}, {how})", json!(fields)), move |app, found| {
                match read(found).as_u64() {
                    Some(n) if n > 0 => app.fills(id, |f| f.all = Some(n)),
                    _ => return app.error("None of the fields fits to this page."),
                }
                if let (Some(tab), Some(id)) = (app.tabs.get_mut(&view), entry_id) {
                    tab.filled = Some((id, origin));
                }
            });
        };
        if same {
            return fill(self);
        }
        let question = if of.is_empty() {
            "This entry does not say for which site it is. Fill it in here?".to_string()
        } else {
            format!("This entry is for {entry}, and not for this site. Fill it in here?")
        };
        let who = guard::origin(&self.backend.frames(view).get(frame).cloned().unwrap_or_default().url).unwrap_or_default();
        self.ask(Ok(view), &who, &question, super::line::choice(&[('n', "no", "no"), ('y', "yes", "")]), "", move |app, answer| {
            if answer.is_some_and(|a| a != "no") {
                fill(app);
            }
        });
    }

    /// Some of the fields that were to be filled in could be.
    pub fn filled(&mut self, data: &Value) {
        self.fills(data[0].as_u64().unwrap_or(0), |f| f.done = Some(data[1].as_u64().unwrap_or(0)));
    }

    /// How many fields there are, and how many were filled in, can arrive in any order.
    fn fills(&mut self, id: u64, change: impl FnOnce(&mut Filling)) {
        let Some(f) = self.filling.as_mut().filter(|f| f.id == id) else { return };
        change(f);
        let (Some(all), Some(done)) = (f.all, f.done) else { return };
        self.filling = None;
        match done {
            n if n == all => self.message(format!("filled {n} field{}", if n == 1 { "" } else { "s" })),
            n => self.error(format!("Only {n} of {all} fields could be filled in.")),
        }
    }

    pub fn store_form(&mut self, window: WindowId, update: bool, info: Option<&str>) -> Result<(), String> {
        let view = self.current(window).ok_or("there is no page")?;
        if self.set("form.store").is_empty() {
            return Err("the setting form.store is empty".into());
        }
        let info = info.map(str::to_string);
        self.find_form(view, move |app, frame, url| {
            let Some(origin) = guard::origin(&url) else { return app.error("This form does not belong to a site.") };
            let names = forms::formats(app.set("form.fields"));
            app.ask_page(view, frame, &format!("br.contents({})", json!(names)), move |app, contents| {
                let contents = read(contents);
                let Value::Object(mut fields) = contents["fields"].clone() else { return app.error("The form cannot be read.") };
                // Whatever a page calls its fields.
                fields.retain(|k, _| !forms::OTHERS.contains(&&**k));
                if contents["masked"] == true {
                    return app.error("The page shows only stars instead of the password, so the form cannot be stored.");
                }
                if fields.is_empty() {
                    return app.message("Nothing is filled in on this form.");
                }
                let known = app.tabs.get(&view).and_then(|t| t.filled.clone()).filter(|(_, o)| *o == origin).map(|(id, _)| id);
                let id = match (update, known) {
                    (true, None) => return app.error("No entry was filled in on this page, so there is none to update."),
                    (true, Some(id)) => id,
                    (false, _) => language::expand(app.set("form.eid"), &|name| match name {
                        "random" => {
                            let (values, _) = language::split_values(app.set("form.eid"));
                            let digits = values.iter().filter(|(n, _)| *n == name).map(|(_, most)| most.unwrap_or(20)).max();
                            Some(new_number(digits.unwrap_or(20)))
                        }
                        "time" => Some(super::now().to_string()),
                        name => forms::part(&url, name),
                    }),
                };
                let values = app.form_values(&url, "form.store.url");
                let mut record = Map::new();
                record.insert("eid".into(), id.clone().into());
                record.insert("type".into(), "form".into());
                record.insert("url".into(), values[0].1.clone().into());
                if let Some(info) = info {
                    record.insert("info".into(), info.into());
                }
                let n = fields.len();
                record.extend(fields);
                app.run_for_form(view, "form.store", &values, Value::Object(record).to_string(), move |app, result| match result {
                    Ok(_) => {
                        app.message(format!("stored {n} field{} of {origin}", if n == 1 { "" } else { "s" }));
                        if let Some(tab) = app.tabs.get_mut(&view) {
                            tab.filled = Some((id, origin));
                        }
                    }
                    Err(e) => app.error(format!("not stored: {e}")),
                });
            });
        });
        Ok(())
    }

    // ---- Text ----

    /// The frame with the cursor.
    fn with_text(&mut self, view: ViewId, then: impl FnOnce(&mut App, usize, String, String) + 'static) {
        let frames = self.backend.frames(view);
        self.ask_frames(view, frames.len(), "document.hasFocus() ? br.text() : null", move |app, found| {
            match found.into_iter().map(read).enumerate().find(|(_, v)| v.is_string()) {
                Some((i, v)) => then(app, i, frames[i].url.clone(), text(&v)),
                None => app.message("The cursor is not in a text field."),
            }
        });
    }

    pub fn edit_text(&mut self, window: WindowId) -> Result<(), String> {
        let view = self.current(window).ok_or("there is no page")?;
        self.with_text(view, move |app, frame, url, text| {
            let path = app.paths.runtime.join(format!("text-{}.txt", crate::random_hex()));
            if let Err(e) = crate::config::write(&path, text.as_bytes()) {
                return app.error(format!("{}: {e}", path.display()));
            }
            app.edit_file(path, move |app, path| {
                let new = std::fs::read(path);
                let _ = std::fs::remove_file(path);
                let Ok(new) = new else { return app.error("The editor has removed the file.") };
                let new = String::from_utf8_lossy(&new).into_owned();
                // Editors end every file with a line break.
                let new = if text.ends_with('\n') { new.as_str() } else { new.strip_suffix('\n').unwrap_or(&new) };
                if new == text {
                    return;
                }
                if !app.is_same_frame(view, frame, &url) {
                    app.backend.set_clipboard(false, new);
                    return app.error("The page has changed in the meantime. The text is in the clipboard.");
                }
                let copy = new.to_string();
                app.ask_page(view, frame, &format!("br.setText({})", json!(new)), move |app, done| {
                    if read(done) != true {
                        app.backend.set_clipboard(false, &copy);
                        app.error("The cursor is not in the text field any more. The text is in the clipboard.");
                    }
                });
            });
        });
        Ok(())
    }

    /// The selected text of the page, which is not known at once.
    pub fn with_selection(&mut self, window: WindowId, then: impl FnOnce(&mut App, String) + 'static) {
        let Some(view) = self.current(window) else { return then(self, String::new()) };
        let n = self.backend.frames(view).len();
        self.ask_frames(view, n, "br.selection()", move |app, found| {
            let found = found.into_iter().map(|r| text(&read(r))).find(|t| !t.is_empty());
            then(app, found.unwrap_or_default());
        });
    }

    pub fn run_js(&mut self, window: WindowId, code: &str, in_page: bool, in_frames: bool, show: bool) -> Result<(), String> {
        let view = self.current(window).ok_or("there is no page")?;
        let n = self.backend.frames(view).len();
        let world = if in_page { crate::backend::World::Page } else { crate::backend::World::Own };
        for frame in 0..if in_frames { n } else { 1 } {
            let id = self.number();
            if show {
                self.replies.insert(id, Box::new(|app, result| app.message(text(&read(result)))));
            }
            self.backend.script(view, frame, world, code, if show { id } else { 0 });
        }
        Ok(())
    }

    /// Presses keys after another, as a person would.
    pub fn press(&mut self, window: WindowId, keys: Vec<Key>) -> Result<(), String> {
        let view = self.current(window).ok_or("there is no page")?;
        self.backend.focus(view);
        for (i, key) in keys.into_iter().enumerate() {
            self.after(Duration::from_millis(10 * i as u64), move |app| app.backend.press(view, &key));
        }
        Ok(())
    }
}

/// A random number with so many digits, of which the first one is not 0.
fn new_number(digits: usize) -> String {
    let mut number = String::new();
    while number.len() < digits {
        let mut bytes = [0; 64];
        getrandom::fill(&mut bytes).expect("the system provides random numbers");
        // Without the largest ones, all digits are equally likely.
        let random = bytes.iter().filter(|b| **b < 250).map(|b| char::from(b'0' + b % 10));
        let is_first = number.is_empty();
        number.extend(random.skip_while(|c| is_first && *c == '0').take(digits - number.len()));
    }
    number
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_short_and_different() {
        for letters in ["as", "asdf", "asdfghjkl"] {
            for n in [1, 2, 3, 4, 5, 8, 9, 10, 11, 40, 81, 82, 200] {
                let all = labels(n, letters);
                assert_eq!(all.len(), n);
                for (i, a) in all.iter().enumerate() {
                    assert!(!a.is_empty() && all.iter().enumerate().all(|(j, b)| i == j || !b.starts_with(a.as_str())), "{letters} {n}: {all:?}");
                }
            }
        }
        assert_eq!(labels(3, "asdf"), ["a", "s", "d"]);
        assert_eq!(labels(6, "asdf").iter().filter(|l| l.len() == 1).count(), 3);
    }

    #[test]
    fn numbers() {
        for digits in [1, 2, 20, 200] {
            for _ in 0..100 {
                let n = new_number(digits);
                assert!(n.len() == digits && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit()), "{n}");
            }
        }
        assert_ne!(new_number(20), new_number(20));
        // All digits, about equally often.
        let many = new_number(10_000);
        assert!(('0'..='9').all(|d| (800..1200).contains(&many.matches(d).count())), "{many}");
    }
}
