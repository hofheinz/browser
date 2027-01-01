//! What is visible apart from web pages: bars, the lines above them, and the pages of the browser.

use super::{App, Over, Tab, now};
use crate::backend::{Area, Colour, DownloadState, Drawing, Input, Item, WindowId};
use crate::bars::{self, Content, Draw, ELEMENTS, Edge};
use crate::commands;
use crate::guard;
use crate::keys::{self, Key, Mode, Name};
use crate::language;
use crate::settings;
use browser_core::bookmark_text::Outline;
use browser_core::host;
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::Instant;

use super::line::Form;

/// Line, beginning, end, and what a click does there.
pub type Place = (i32, i32, i32, Over);

/// Lines above the bars, from top to bottom.
struct Rows<'a> {
    app: &'a App,
    width: i32,
    gap: i32,
    items: Vec<Item>,
    lines: i32,
    places: Vec<Place>,
}

impl Rows<'_> {
    fn measure(&self, text: &str, bold: bool) -> i32 {
        self.app.backend.measure(text, bold)
    }

    /// Begins another line and returns its number.
    fn line(&mut self, background: Colour) -> i32 {
        self.items.push(Item { line: self.lines, x: 0, width: self.width, background, ..Item::default() });
        self.lines += 1;
        self.lines - 1
    }

    fn write(&mut self, line: i32, x: i32, width: i32, text: &str, foreground: Colour, bold: bool) {
        self.items.push(Item { line, x, width, text: text.into(), foreground, bold, ..Item::default() });
    }

    /// Breaks a text into lines that fit.
    fn wrap(&self, text: &str) -> Vec<String> {
        let max = (self.width - 2 * self.gap).max(1);
        let mut all = Vec::new();
        for paragraph in text.lines() {
            let mut line = String::new();
            for word in paragraph.split(' ') {
                let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
                if self.measure(&longer, false) <= max {
                    line = longer;
                    continue;
                }
                if !line.is_empty() {
                    all.push(std::mem::take(&mut line));
                }
                // Addresses can be longer than a line.
                for c in word.chars() {
                    line.push(c);
                    if line.chars().count() > 1 && self.measure(&line, false) > max {
                        line.pop();
                        all.push(std::mem::replace(&mut line, c.into()));
                    }
                }
            }
            all.push(line);
        }
        all
    }

    fn text(&mut self, text: &str, most: usize, foreground: Colour, background: Colour) {
        let mut all = self.wrap(text);
        if all.len() > most {
            all.truncate(most);
            all.push("…".into());
        }
        for t in all {
            let line = self.line(background);
            self.write(line, self.gap, self.width - 2 * self.gap, &t, foreground, false);
        }
    }
}

impl App {
    /// Draws everything that has changed.
    pub fn show(&mut self) {
        if self.quitting {
            return;
        }
        let all: Vec<WindowId> = self.windows.keys().copied().collect();
        for window in all {
            self.show_window(window);
        }
    }

    fn show_window(&mut self, window: WindowId) {
        let asked = self.active_ask(window).map(|a| (a.id, matches!(a.form, Form::Line { .. }).then(|| a.line.clone())));
        let w = self.windows.get_mut(&window).expect("listed");
        if w.shown != asked.as_ref().map(|(id, _)| *id) {
            w.shown = asked.as_ref().map(|(id, _)| *id);
            if let Some((_, line)) = asked {
                if let Some(line) = line {
                    self.backend.set_input(window, &line, None, 0);
                }
                let current = self.windows[&window].current;
                let w = self.windows.get_mut(&window).expect("listed");
                let ask = if w.asks.is_empty() { self.tabs.get_mut(&current).and_then(|t| t.asks.front_mut()) } else { w.asks.front_mut() };
                if let Some(ask) = ask {
                    ask.since = Some(Instant::now());
                }
            }
        }
        let width = self.windows[&window].width;
        if width <= 0 {
            return;
        }
        let height = self.line_height + 2 * self.config.settings.number("bar.padding") as i32;
        let mut drawings = self.bars(window, width, height);
        let (over, places, input) = self.over(window, width, height);
        drawings.push((Area::Over, over));
        let title = language::expand(self.set("window.title"), &|name| self.value(window, name, None));

        let w = self.windows.get_mut(&window).expect("listed");
        w.over = places;
        for (area, drawing) in drawings {
            if w.drawn.get(&(area as u8)) != Some(&drawing) {
                self.backend.draw(window, area, &drawing);
                w.drawn.insert(area as u8, drawing);
            }
        }
        if w.title != title {
            self.backend.title(window, &title);
            w.title = title;
        }
        if w.input != input {
            w.input = input;
            match input {
                Some(i) => self.backend.show_input(window, &i),
                None => {
                    self.backend.hide_input(window);
                    self.focus_page(window);
                }
            }
        }
    }

    fn tab_text(&self, i: usize, tab: &Tab) -> String {
        let text = language::expand(self.set("tab.text"), &|name| self.tab_value(tab, name).or_else(|| (name == "index").then(|| (i + 1).to_string())));
        // Values without content leave no gaps.
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn bars(&mut self, window: WindowId, width: i32, height: i32) -> Vec<(Area, Drawing)> {
        let w = &self.windows[&window];
        let tabs: Vec<bars::Tab> = w
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(i, v)| {
                let tab = self.tabs.get(v)?;
                Some(bars::Tab { view: *v, text: self.tab_text(i, tab), current: *v == w.current })
            })
            .collect();
        let measure = |text: &str, bold: bool| self.backend.measure(text, bold);
        let draw = Draw { settings: &self.config.settings, measure: &measure, width };
        let values = |name: &str| self.value(window, name, None);
        let url = self.windows.get(&window).and_then(|w| self.tabs.get(&w.current)).map_or("", |t| t.address());
        let content = Content { values: &values, tabs: &tabs, mode: self.mode(window), url };
        let background = self.colour(if w.private { "color.private.background" } else { "color.bar.background" });
        let mut hits = BTreeMap::new();
        let mut drawings = Vec::new();
        for (area, edge) in [(Area::Top, Edge::Top), (Area::Bottom, Edge::Bottom)] {
            let mut drawing = Drawing { lines: 0, height, background, items: Vec::new() };
            for bar in self.config.bars.iter().filter(|b| b.edge == edge && tabs.len() >= b.tabs && !w.fullscreen) {
                let (items, places) = draw.bar(bar, drawing.lines, &content);
                drawing.items.extend(items);
                hits.insert((area as u8, drawing.lines), places);
                drawing.lines += 1;
            }
            drawings.push((area, drawing));
        }
        self.windows.get_mut(&window).expect("listed").hits = hits;
        drawings
    }

    /// Messages, questions, the line for typing and proposals for it.
    fn over(&self, window: WindowId, width: i32, height: i32) -> (Drawing, Vec<Place>, Option<Input>) {
        let w = &self.windows[&window];
        let gap = (self.backend.measure("0", false) / 2).max(1);
        let mut rows = Rows { app: self, width, gap, items: Vec::new(), lines: 0, places: Vec::new() };
        let mut input = None;
        let (foreground, background) = (self.colour("color.prompt.foreground"), self.colour("color.prompt.background"));
        if let Some((text, _)) = &w.notice {
            let end = self.keys_for(Mode::Normal, &["escape"]).unwrap_or("The command escape".into());
            let first = if w.mode == Mode::Normal { None } else { self.keys_for(w.mode, &["mode normal"]) };
            let text = format!("{text} {}{end} ends this.", first.map_or(String::new(), |k| format!("{k}, then ")));
            rows.text(&text, 3, self.colour("color.question.foreground"), self.colour("color.question.background"));
        }
        if let Some(m) = &w.message {
            let background = self.colour(if m.is_error { "color.error.background" } else { "color.message.background" });
            rows.text(&m.text, 12, self.colour("color.message.foreground"), background);
        }
        if let Some(prompt) = &w.prompt {
            let most = self.config.settings.number("completion.lines") as usize;
            let first = prompt.chosen.map_or(0, |c| (c + 1 + most / 2).saturating_sub(most)).min(prompt.proposals.len().saturating_sub(most));
            let shown: Vec<_> = prompt.proposals.iter().enumerate().skip(first).take(most).collect();
            let widest = shown.iter().map(|(_, p)| rows.measure(&p.text, false)).max().unwrap_or(0);
            let column = if shown.iter().all(|(_, p)| p.more.is_empty()) { width } else { (widest + 4 * gap).min(width * 3 / 5) };
            for (i, p) in shown {
                let (f, more, b) = if prompt.chosen == Some(i) {
                    let f = self.colour("color.completion.current.foreground");
                    (f, f, self.colour("color.completion.current.background"))
                } else {
                    (self.colour("color.completion.foreground"), self.colour("color.completion.more"), self.colour("color.completion.background"))
                };
                let line = rows.line(b);
                rows.write(line, gap, column - 2 * gap, &p.text, f, false);
                rows.write(line, column + gap, width - column - 2 * gap, &p.more, more, false);
                rows.places.push((line, 0, width, Over::Proposal(i)));
            }
            let line = rows.line(background);
            let x = gap + rows.measure(":", false);
            rows.write(line, gap, x - gap, ":", foreground, false);
            input = Some(Input { area: Area::Over, line, x, width: width - x - gap, secret: false, foreground, background });
        } else if let Some(ask) = self.visible_ask(window) {
            let (f, b) = (self.colour("color.question.foreground"), self.colour("color.question.background"));
            if !ask.who.is_empty() {
                let line = rows.line(b);
                rows.write(line, gap, width - 2 * gap, &ask.who, f, true);
            }
            match &ask.form {
                _ if self.active_ask(window).is_none() => {
                    rows.text(&ask.text, 15, f, b);
                    let keys = self.keys_for(self.mode(window), &["mode normal", "escape"]);
                    let text = format!("{}answer", keys.map_or(String::new(), |k| format!("{k} to ")));
                    let line = rows.line(b);
                    let wide = rows.measure(&text, true);
                    rows.write(line, gap, wide, &text, f, true);
                    rows.places.push((line, gap, gap + wide, Over::Answer));
                }
                Form::Choice(all) => {
                    rows.text(&ask.text, 15, f, b);
                    let mut line = rows.line(b);
                    let mut x = gap;
                    for (key, text, _) in all {
                        let (key_text, text) = (format!("[{key}]"), format!(" {text}"));
                        let (a, t) = (rows.measure(&key_text, true), rows.measure(&text, false));
                        if x > gap && x + a + t > width {
                            line = rows.line(b);
                            x = gap;
                        }
                        rows.write(line, x, a, &key_text, f, true);
                        rows.write(line, x + a, t, &text, f, false);
                        rows.places.push((line, x, x + a + t, Over::Choice(*key)));
                        x += a + t + 4 * gap;
                    }
                }
                Form::Line { secret, .. } => {
                    let text = format!("{}:", ask.text);
                    let wide = gap + rows.measure(&text, false) + gap;
                    // On one line, if enough is left for the answer.
                    let fits = wide < width / 2;
                    if !fits {
                        rows.text(&text, 15, f, b);
                    }
                    let line = rows.line(if fits { b } else { background });
                    let x = if fits { wide } else { gap };
                    if fits {
                        rows.write(line, gap, wide - gap, &text, f, false);
                        rows.items.push(Item { line, x: x - gap / 2, width: width - x + gap, background, ..Item::default() });
                    }
                    input = Some(Input { area: Area::Over, line, x, width: width - x - gap, secret: *secret, foreground, background });
                }
            }
        }
        (Drawing { lines: rows.lines, height, background, items: rows.items }, rows.places, input)
    }

    // ---- Mouse ----

    /// A button or the wheel was used on a bar.
    pub fn clicked(&mut self, window: WindowId, area: u8, line: i32, x: i32, button: u8) {
        let Some(w) = self.windows.get(&window) else { return };
        self.active = window;
        if area == Area::Over as u8 {
            let place = w.over.iter().find(|(l, from, to, _)| *l == line && (*from..*to).contains(&x)).map(|(.., p)| *p);
            return match (place, button) {
                (Some(Over::Proposal(i)), 1) => self.take_proposal(window, i),
                (Some(Over::Proposal(_)), 4) => self.complete(window, -1),
                (Some(Over::Proposal(_)), 5) => self.complete(window, 1),
                (Some(Over::Choice(c)), 1) => self.choose(window, Key::plain(Name::Char(c))),
                (Some(Over::Answer), 1) => self.set_mode(window, Mode::Normal),
                _ => {}
            };
        }
        let Some(hit) = w.hits.get(&(area, line)).and_then(|all| all.iter().find(|h| (h.from..h.to).contains(&x))).cloned() else { return };
        match (hit.actions.get(&button), hit.tab, button) {
            (Some(command), tab, _) => {
                self.target = tab;
                self.run(window, command, None);
                self.target = None;
            }
            (None, Some(tab), 1) => self.select(tab),
            (None, Some(tab), 2) => self.close_tab(tab),
            _ => {}
        }
    }

    // ---- Values ----

    fn tab_value(&self, tab: &Tab, name: &str) -> Option<String> {
        let plan = || self.guard.plan(tab.address());
        let when = |condition: bool, text: &str| if condition { text.to_string() } else { String::new() };
        Some(match name {
            "url" => tab.address().into(),
            "title" => tab.name().into(),
            "host" => host::of_url(tab.address()).unwrap_or("").into(),
            "origin" => guard::origin(tab.address()).unwrap_or_default(),
            "site" => guard::site(tab.address()),
            "hover" => tab.hover.clone(),
            "scroll" => match tab.scroll {
                None => "all".into(),
                Some(0) => "top".into(),
                Some(100) => "end".into(),
                Some(n) => format!("{n}%"),
            },
            "zoom" => if tab.zoom == 100 { String::new() } else { format!("{}%", tab.zoom) },
            "progress" => if tab.loading { format!("{}%", tab.progress) } else { String::new() },
            "found" => match tab.found {
                Some((_, 0)) => "not found".into(),
                Some((n, of)) => format!("{n}/{of}"),
                None => String::new(),
            },
            "blocked" => match self.guard.blocked(tab.address()) {
                0 => String::new(),
                n => format!("{n} blocked"),
            },
            "javascript" => when(guard::is_web(tab.address()) && !plan().javascript, "-js"),
            "cookies" => match plan().cookies.as_str() {
                "block" => "-cookies".into(),
                "allow" => "keep".into(),
                _ => String::new(),
            },
            "trusted" => when(plan().trusted.is_some(), "unfiltered"),
            "audio" => if tab.muted { "[muted]".into() } else { when(tab.audible, "[sound]") },
            "private" => when(tab.private, "private"),
            _ => return None,
        })
    }

    /// What `{name}` stands for in commands and bars.
    pub fn value(&self, window: WindowId, name: &str, count: Option<u32>) -> Option<String> {
        let w = self.windows.get(&window);
        if let Some(value) = self.tab(window).and_then(|t| self.tab_value(t, name)) {
            return Some(value);
        }
        Some(match name {
            "index" => w.and_then(|w| w.tabs.iter().position(|t| Some(*t) == self.current(window))).map_or(String::new(), |i| (i + 1).to_string()),
            "total" => w.map_or(0, |w| w.tabs.len()).to_string(),
            "count" => count.map_or(String::new(), |c| c.to_string()),
            "mode" => match self.mode(window) {
                _ if self.choices(window).is_some() => "question".into(),
                Mode::Normal => String::new(),
                mode => mode.name().into(),
            },
            "keys" => w.map_or(String::new(), |w| match &w.hints {
                Some(h) => h.typed().into(),
                None => w.typed.show(),
            }),
            "message" => self.messages.back().map_or(String::new(), |(_, t)| t.clone()),
            "clipboard" => self.backend.clipboard(false).trim().into(),
            "primary" => self.backend.clipboard(true).trim().into(),
            "downloads" => {
                let running: Vec<_> = self.downloads.iter().filter(|d| d.state == DownloadState::Running).collect();
                let size: u64 = running.iter().filter_map(|d| d.size).sum();
                let received: u64 = running.iter().filter(|d| d.size.is_some()).map(|d| d.received).sum();
                match (running.len(), received.saturating_mul(100).checked_div(size)) {
                    (0, _) => String::new(),
                    (n, None) => format!("{n} downloading"),
                    (n, Some(percent)) => format!("{n} downloading {percent}%"),
                }
            }
            "sync" => {
                let text = if self.sync.is_running { "syncing" } else if self.sync.error.is_some() { "sync failed" } else { "" };
                text.into()
            }
            "version" => self.version(),
            "config" => self.paths.config.display().to_string(),
            // Known, but there is no tab.
            _ if ELEMENTS.iter().any(|(n, _)| *n == name) || matches!(name, "origin" | "site") => String::new(),
            _ => return None,
        })
    }

    fn version(&self) -> String {
        let v = self.backend.versions();
        format!("{} {} with Chromium {}, security fixes of {}", v.toolkit, v.engine, v.chromium, v.security)
    }

    // ---- Pages ----

    pub fn failure_page(&self, url: &str, text: &str) -> String {
        let form = |line: &str| format!("<p>{}</p>", escape(line));
        let body: String = text.lines().map(form).collect();
        page("Not loaded", &format!("<p><b>{}</b></p>{body}<p>The command reload tries it again.</p>", escape(url)))
    }

    /// One of the pages `browser:…`.
    pub fn internal_page(&self, url: &str) -> Option<String> {
        let name = url.strip_prefix("browser:")?.split('#').next()?;
        let (name, after) = name.split_once('?').unwrap_or((name, ""));
        Some(match name {
            "" | "start" => self.start_html(),
            "help" => page("Help", HELP),
            "commands" => commands_html(),
            "settings" => self.settings_html(),
            "keys" => self.keys_html(),
            "bars" => bars_html(),
            "site" => self.site_html(&super::run::percent_decode(after)),
            "lists" => self.lists_html(),
            "bookmarks" => page("Bookmarks", &self.bookmarks_html()),
            "messages" => {
                let rows: String = self.messages.iter().rev().map(|(t, m)| format!("<tr><td>{}<td><pre>{}</pre>", ago(*t), escape(m))).collect();
                page("Messages", &format!("<table>{rows}</table>"))
            }
            "downloads" => self.downloads_html(),
            "sync" => self.sync_html(),
            "version" => {
                let v = self.backend.versions();
                let rows = [("Browser", env!("CARGO_PKG_VERSION").to_string()), ("QtWebEngine", v.engine), ("Qt", v.toolkit), ("Based on Chromium", v.chromium), ("With security fixes of Chromium", v.security)];
                let rows: String = rows.iter().map(|(n, v)| format!("<tr><td>{n}<td>{}", escape(v))).collect();
                page("Version", &format!("<table>{rows}</table><p>This program is free software under the GNU General Public License, version 3.</p>"))
            }
            _ => return None,
        })
    }

    fn start_html(&self) -> String {
        let keys = |command: &str| {
            let found = self.config.bindings.list(Mode::Normal).filter(|(_, c)| *c == command).map(|(k, _)| keys::show(k)).min_by_key(|k| k.len());
            found.map_or(String::new(), |k| format!("<kbd>{}</kbd>", escape(&k)))
        };
        let help = [("prompt open", "open an address"), ("prompt", "type a command"), ("hint", "follow a link"), ("prompt open --tab", "open an address in a tab")];
        let help: Vec<String> = help.iter().map(|(c, t)| (keys(c), t)).filter(|(k, _)| !k.is_empty()).map(|(k, t)| format!("{k} {t}")).collect();
        page("Start", &format!("<p>{} · <a href=browser:help>help</a></p>{}", help.join(" · "), self.bookmarks_html()))
    }

    fn bookmarks_html(&self) -> String {
        let outline = Outline::from_store(&self.guard.engine.store());
        let mut html = String::new();
        for folder in &outline.folders {
            if folder.entries.is_empty() {
                continue;
            }
            if !folder.path.is_empty() {
                html += &format!("<h2>{}</h2>", escape(&folder.path.join(" / ")));
            }
            html += "<ul>";
            for e in &folder.entries {
                let title = if e.title.is_empty() { &e.url } else { &e.title };
                html += &format!("<li><a href=\"{}\">{}</a> <small>{}</small>", escape(&e.url), escape(title), escape(host::of_url(&e.url).unwrap_or("")));
            }
            html += "</ul>";
        }
        html
    }

    fn settings_html(&self) -> String {
        let s = &self.config.settings;
        let mut rows = String::new();
        for name in s.names() {
            let Some(d) = settings::find(&name) else { continue };
            let value = escape(s.get(&name));
            let value = if s.is_default(&name) { value } else { format!("<b>{value}</b>") };
            let values = match d.kind {
                settings::Kind::OneOf(all) => format!(" One of: {}.", all.join(", ")),
                settings::Kind::Bool => " true or false.".into(),
                _ => String::new(),
            };
            rows += &format!("<tr id=\"{0}\"><td>{0}<td>{value}<td>{1}{values}", escape(&name), escape(d.help));
        }
        let families: String = settings::FAMILIES.iter().map(|d| format!("<dt>{}…<dd>{}", d.name, escape(d.help))).collect();
        page(
            "Settings",
            &format!("<p>Changed with <code>set</code>, in {} or after <kbd>:</kbd>. Bold values differ from the default.</p><table>{rows}</table><h2>Names of your own</h2><dl>{families}</dl>", escape(&self.paths.config.display().to_string())),
        )
    }

    fn keys_html(&self) -> String {
        let mut body = "<p>Changed with <code>bind</code> and <code>unbind</code>.</p>".to_string();
        for mode in [Mode::Normal, Mode::Insert, Mode::Pass, Mode::Prompt, Mode::Hint] {
            let rows: String = self.config.bindings.list(mode).map(|(k, c)| format!("<tr><td><kbd>{}</kbd><td><code>{}</code>", escape(&keys::show(k)), escape(c))).collect();
            body += &format!("<h2>Mode {}</h2><table>{rows}</table>", mode.name());
        }
        if !self.config.aliases.is_empty() {
            let rows: String = self.config.aliases.iter().map(|(n, c)| format!("<tr><td>{}<td><code>{}</code>", escape(n), escape(c))).collect();
            body += &format!("<h2>Aliases</h2><table>{rows}</table>");
        }
        page("Keys", &body)
    }

    /// What the site of an address may do, and what it has loaded.
    fn site_html(&self, url: &str) -> String {
        if !guard::is_web(url) {
            return page("Site", "<p>The command <code>open browser:site</code> shows this for the page that is open.</p>");
        }
        let view = self.guard.engine.store().site_view(url);
        let text = |v: &Value| v.as_str().map_or_else(|| if v.is_null() { String::new() } else { v.to_string() }, str::to_string);
        let mut body = format!("<p><b>{}</b></p>", escape(&text(&view["host"])));
        if let Some(t) = view["trusted"].as_str() {
            body += &format!("<p>Nothing is filtered here, because of the entry {} (<code>trust</code> removes it).</p>", escape(t));
        }
        body += "<h2>Switches</h2><p>Changed with <code>site</code>, for example <code>site cookies allow</code>, or for good with <code>site --keep …</code>.</p><table>";
        for (name, v) in view["switches"].as_object().into_iter().flatten() {
            let from = v["from"].as_str().map_or(String::new(), |f| format!("because of {f}"));
            body += &format!("<tr><td>{}<td>{}<td>{}", escape(name), escape(&text(&v["value"])), escape(&from));
        }
        body += "</table>";
        let all = self.guard.requests(url);
        let mut hosts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for e in &all {
            let counts = hosts.entry(host::of_url(&e.url).unwrap_or("").into()).or_default();
            if e.blocked { counts.1 += 1 } else { counts.0 += 1 }
        }
        let rows: String = hosts.iter().map(|(h, (a, b))| format!("<tr><td>{}<td>{a}<td>{b}", escape(h))).collect();
        body += &format!("<h2>Hosts</h2><p>Rules are added with <code>rule</code>, for example <code>rule {} example.com * block</code>.</p><table><tr><th>Host<th>Loaded<th>Blocked{rows}</table>", escape(&guard::site(url)));
        let rows: String = all
            .iter()
            .map(|e| format!("<tr><td>{}<td>{}<td>{}<td>{}", if e.blocked { "blocked" } else { "" }, e.kind.as_str(), escape(&shorten(&e.url, 200)), escape(&shorten(&e.reason, 200))))
            .collect();
        body += &format!("<h2>Requests</h2><table>{rows}</table>");
        page("Site", &body)
    }

    fn lists_html(&self) -> String {
        let all = serde_json::to_value(self.guard.engine.list_status()).unwrap_or_default();
        let mut groups: BTreeMap<String, String> = BTreeMap::new();
        for l in all.as_array().into_iter().flatten() {
            let text = |name: &str| escape(l[name].as_str().unwrap_or(""));
            let changed = l["changed_ms"].as_u64().filter(|t| *t > 0).map_or(String::new(), |t| ago(t / 1000));
            let on = if l["on"] == true { "<b>on</b>" } else { "" };
            *groups.entry(text("group")).or_default() += &format!("<tr><td>{on}<td>{}<td>{}<td>{changed}<td>{}", text("id"), text("title"), text("error"));
        }
        let body: String = groups.iter().map(|(g, rows)| format!("<h2>{g}</h2><table>{rows}</table>")).collect();
        page("Filter lists", &format!("<p>Switched with <code>list &lt;name&gt; on</code> or <code>off</code>. Any other list can be added in the same way, by its address. <code>lists-update</code> updates all of them, <code>edit filters</code> is for your own.</p>{body}"))
    }

    fn downloads_html(&self) -> String {
        let mut rows = String::new();
        for (i, d) in self.downloads.iter().enumerate().rev() {
            let size = d.size.map_or(String::new(), |s| format!(" of {}", super::data::bytes(s)));
            let state = match &d.state {
                DownloadState::Waiting => "waiting for an answer".into(),
                DownloadState::Running => format!("{}{size}", super::data::bytes(d.received)),
                DownloadState::Done => "done".into(),
                DownloadState::Cancelled => "cancelled".into(),
                DownloadState::Failed(e) => format!("failed: {e}"),
            };
            rows += &format!("<tr><td>{}<td>{}<td>{}", i + 1, escape(&d.path.display().to_string()), escape(&state));
        }
        page("Downloads", &format!("<p><code>download-cancel &lt;number&gt;</code> cancels one, <code>download-open</code> opens the last one.</p><table>{rows}</table>"))
    }

    fn sync_html(&self) -> String {
        let state = match (self.is_sync_on(), self.is_sync_connected()) {
            (false, _) => "Off.".to_string(),
            (true, false) => "Set up, but not connected yet. The command is <code>sync-connect</code>.".into(),
            _ if self.sync.success == 0 => "Connected.".into(),
            _ => format!("Connected. Last time: {}.", ago(self.sync.success)),
        };
        let error = self.sync.error.as_ref().map_or(String::new(), |e| format!("<p><b>{}</b></p>", escape(e)));
        let sharing = self.guard.engine.sharing();
        let groups: String = sharing["groups"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|g| {
                let with = match g["share"].as_str() {
                    Some("all") => "all devices",
                    Some("kind") => "other computers",
                    _ => "nobody",
                };
                let name = g["group"].as_str().unwrap_or("");
                let what = match name {
                    "sites" => "rules and switches of sites",
                    "filters" => "filter lists and own filters",
                    "settings" => "settings of the app on phones",
                    "view" => "size of pages",
                    "toolbars" => "toolbars of the app on phones",
                    _ => "",
                };
                format!("<tr><td>{name}<td>{what}<td>{with}")
            })
            .collect();
        let devices = self.guard.engine.sync_devices();
        let devices: String = devices
            .as_array()
            .into_iter()
            .flatten()
            .map(|d| format!("<tr><td>{}<td>{}", escape(d["about"]["name"].as_str().or(d["id"].as_str()).unwrap_or("")), ago(d["written_ms"].as_u64().unwrap_or(0) / 1000)))
            .collect();
        page("Synchronisation", &format!("<p>{state}</p>{error}{SYNC_HELP}<h2>What is shared with whom</h2><p>Changed with <code>sync-share &lt;group&gt; all</code>, <code>kind</code> or <code>none</code>.</p><table>{groups}</table><h2>Other devices</h2><table>{devices}</table>"))
    }

    /// For tests and scripts: what would be drawn, as text.
    #[cfg(test)]
    pub fn lines(&self, window: WindowId, area: Area) -> Vec<String> {
        let Some(d) = self.windows[&window].drawn.get(&(area as u8)) else { return Vec::new() };
        let mut lines = vec![Vec::new(); d.lines as usize];
        for i in d.items.iter().filter(|i| !i.text.is_empty()) {
            lines[i.line as usize].push(i.text.as_str());
        }
        lines.into_iter().map(|l| l.join("|")).collect()
    }
}

fn shorten(text: &str, most: usize) -> String {
    if text.chars().count() <= most { text.into() } else { text.chars().take(most).chain(['…']).collect() }
}

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&#39;",
            c => out.push(c),
        }
    }
    out
}

fn ago(time: u64) -> String {
    let (n, unit) = match now().saturating_sub(time) {
        0..60 => return "just now".into(),
        s @ 60..3600 => (s / 60, "minute"),
        s @ 3600..86400 => (s / 3600, "hour"),
        s => (s / 86400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

const STYLE: &str = ":root{color-scheme:light dark}body{font:15px/1.5 sans-serif;max-width:70em;margin:2em auto;padding:0 1em}h1{font-size:1.4em}h2{font-size:1.1em;margin-top:1.5em}\
table{border-collapse:collapse}td,th{padding:.15em 1em .15em 0;vertical-align:top;text-align:left;overflow-wrap:anywhere}td:first-child{white-space:nowrap}small{opacity:.6}pre{margin:0;white-space:pre-wrap}dt{font-family:monospace;margin-top:.6em}\
kbd,code{font-family:monospace}kbd{border:1px solid;border-radius:3px;padding:0 .3em}ul{padding-left:1.2em}";

fn page(title: &str, body: &str) -> String {
    format!("<!doctype html><html lang=en><meta charset=utf-8><title>{title}</title><style>{STYLE}</style><h1>{title}</h1>{body}")
}

fn commands_html() -> String {
    let all: String = commands::ALL.iter().map(|d| format!("<dt id=\"{}\">{}<dd>{}", d.name, escape(&d.usage()), escape(d.help))).collect();
    page("Commands", &format!("<p>They can be typed after <kbd>:</kbd>, bound to keys, put on buttons, written into the configuration, or sent from a shell: <code>browser ':open example.org'</code>.</p><dl>{all}</dl>"))
}

fn bars_html() -> String {
    let all: String = ELEMENTS.iter().map(|(n, h)| format!("<tr><td>{n}<td>{}", escape(h))).collect();
    page("Bars", &format!("{BARS_HELP}<h2>Elements</h2><table>{all}</table>"))
}

const HELP: &str = "<p>Keys are commands: <kbd>o</kbd> opens an address, <kbd>f</kbd> shows labels to follow links, <kbd>/</kbd> searches, \
<kbd>d</kbd> closes a tab, <kbd>J</kbd> and <kbd>K</kbd> change it, <kbd>:</kbd> is for typing any command. In text fields, all keys go to the page until <kbd>&lt;Escape&gt;</kbd>.</p><ul>\
<li><a href=browser:commands>Commands</a><li><a href=browser:keys>Keys</a><li><a href=browser:settings>Settings</a><li><a href=browser:bars>Bars</a>\
<li><a href=browser:bookmarks>Bookmarks</a><li><a href=browser:lists>Filter lists</a><li><a href=browser:downloads>Downloads</a><li><a href=browser:sync>Synchronisation</a>\
<li><a href=browser:messages>Messages</a><li><a href=browser:version>Version</a></ul>\
<h2>Files</h2><p>The command <code>edit</code> opens them, and the browser notices when they change.</p>\
<dl><dt>config<dd>Settings, keys and bars: one command per line.<dt>bookmarks<dd>One per line: an address, then a title. <code>[Folder]</code> begins a folder. The program <code>browser-bookmarks</code> changes them, too.\
<dt>rules<dd>What sites may do, as in uBlock Origin.<dt>filters<dd>Your own filters.</dl>\
<h2>Values</h2><p>In commands, <code>{url} {title} {host} {origin} {site} {hover} {selection} {clipboard} {primary} {count} {index} {total}</code> and the other elements of bars are replaced.</p>";

const BARS_HELP: &str = "<p>Each line <code>bar</code> in the configuration adds a bar. The first one replaces those that are there by default:</p>\
<pre>bar --tabs=2 top tabs*\nbar bottom mode keys url* button(text=\"[fill]\",click=\"fill\") blocked scroll</pre>\
<p><code>*</code> lets an element fill what is left, <code>*2</code> twice as much as others. In brackets: <code>text</code> (with {…}), <code>width</code>, <code>min</code>, <code>max</code> in characters, \
<code>align</code> (left, centre, right), <code>bold</code>, <code>foreground</code>, <code>background</code>, and commands for <code>click</code>, <code>middle</code>, <code>right</code>, <code>wheel-up</code>, <code>wheel-down</code>. \
With <code>--tabs=2</code>, a bar is only there with at least two tabs.</p>";

const SYNC_HELP: &str = "<p>Rules, filters and bookmarks can be the same on several computers and phones. They are encrypted before they leave this computer. In the configuration:</p>\
<pre>set sync.kind webdav\nset sync.url https://dav.example.org/browser\nset sync.user name\nset sync.password pass show dav</pre>\
<p>For <code>caldav</code> and <code>carddav</code>, the address is that of a calendar or an address book made for it, for <code>folder</code> a path. Then <code>sync-connect</code> asks once for the password that encrypts the data.</p>";
