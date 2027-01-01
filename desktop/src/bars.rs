//! Bars: lines of text around the page. Reads their description, and decides what is where.

use crate::backend::{Align, Colour, Elide, Item, ViewId};
use crate::keys::Mode;
use crate::language;
use crate::settings::{self, Settings};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub edge: Edge,
    /// Only shown with at least so many tabs.
    pub tabs: usize,
    pub elements: Vec<Element>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element {
    pub name: String,
    /// Share of the free space.
    weight: Option<f64>,
    /// In characters.
    min: Option<f64>,
    max: Option<f64>,
    text: Option<String>,
    align: Option<Align>,
    bold: bool,
    foreground: Option<Colour>,
    background: Option<Colour>,
    /// Commands by mouse button.
    actions: BTreeMap<u8, String>,
}

/// Every element, and what its value is. The first ones are not just texts.
pub const ELEMENTS: &[(&str, &str)] = &[
    ("tabs", "The tab bar. A click selects a tab, the middle button closes it"),
    ("url", "Address. A click makes it editable"),
    ("space", "Nothing"),
    ("text", "What the setting \"text\" says"),
    ("button", "The same"),
    ("title", "Title of the page"),
    ("host", "Host of the page"),
    ("mode", "Mode of the keyboard, if it is not normal"),
    ("keys", "Keys typed so far"),
    ("hover", "Address of the link under the mouse, after an arrow"),
    ("scroll", "Position in the page"),
    ("zoom", "Size of the page, if it is not normal"),
    ("progress", "How much of the page is loaded"),
    ("found", "Number of the marked place, and of all places found"),
    ("blocked", "Number of requests blocked on this page"),
    ("javascript", "\"-js\" if scripts are off"),
    ("cookies", "\"keep\" if the data of this site stay, \"-cookies\" if it cannot store any"),
    ("trusted", "\"unfiltered\" if filtering is off"),
    ("audio", "Whether the page plays sound"),
    ("private", "\"private\" in private windows"),
    ("index", "Number of the tab"),
    ("total", "Number of tabs"),
    ("message", "The last message"),
    ("downloads", "Progress of downloads"),
    ("sync", "\"syncing\" while it happens, or that it failed"),
    ("version", "Version of the engine"),
];

fn is_element(name: &str) -> bool {
    ELEMENTS.iter().any(|(n, _)| *n == name)
}

pub fn parse(edge: &str, tabs: Option<&str>, text: &str) -> Result<Bar, String> {
    let edge = match edge {
        "top" => Edge::Top,
        "bottom" => Edge::Bottom,
        _ => return Err(format!("a bar is at the top or bottom, not \"{edge}\"")),
    };
    let tabs = tabs.map_or(Ok(0), |t| t.parse().map_err(|_| format!("\"{t}\" is not a number of tabs")))?;
    let mut elements = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        elements.push(element(&mut rest)?);
        rest = rest.trim_start();
    }
    if elements.is_empty() {
        return Err("a bar needs elements".into());
    }
    Ok(Bar { edge, tabs, elements })
}

/// Takes characters off the beginning of a text.
fn take<'a>(text: &mut &'a str, accept: impl Fn(char) -> bool) -> &'a str {
    let end = text.find(|c| !accept(c)).unwrap_or(text.len());
    let (taken, rest) = text.split_at(end);
    *text = rest;
    taken
}

fn element(text: &mut &str) -> Result<Element, String> {
    let name = take(text, |c| c.is_ascii_lowercase() || c == '-');
    if !is_element(name) {
        let whole = if name.is_empty() { text.split_whitespace().next().unwrap_or("") } else { name };
        return Err(match crate::commands::similar_to(whole, ELEMENTS.iter().map(|(n, _)| *n)) {
            Some(other) => format!("unknown element \"{whole}\"; maybe you meant \"{other}\""),
            None => format!("unknown element \"{whole}\""),
        });
    }
    let mut e = Element { name: name.into(), ..Element::default() };
    if let Some(rest) = text.strip_prefix('*') {
        *text = rest;
        let weight = take(text, |c| c.is_ascii_digit() || c == '.');
        e.weight = Some(if weight.is_empty() { 1.0 } else { weight.parse().ok().filter(|w| *w > 0.0).ok_or_else(|| format!("{name}: \"{weight}\" is not a weight"))? });
    }
    if let Some(rest) = text.strip_prefix('(') {
        *text = rest;
        loop {
            take(text, |c| c.is_whitespace() || c == ',');
            if let Some(rest) = text.strip_prefix(')') {
                *text = rest;
                break;
            }
            let key = take(text, |c| c.is_ascii_lowercase() || c == '-');
            let value = match text.strip_prefix('=') {
                Some(rest) => {
                    *text = rest;
                    value(text)?
                }
                None if text.is_empty() => return Err(format!("{name}: a closing ) is missing")),
                None if key == "bold" => "true".into(),
                None => return Err(format!("{name}: expected \"=\" after \"{key}\"")),
            };
            e.set(key, &value).map_err(|m| format!("{name}: {m}"))?;
        }
    }
    if !text.is_empty() && !text.starts_with(char::is_whitespace) {
        return Err(format!("{name}: unexpected \"{}\"", text.split_whitespace().next().unwrap_or("")));
    }
    Ok(e)
}

fn value(text: &mut &str) -> Result<String, String> {
    let Some(quote) = text.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
        return Ok(take(text, |c| !c.is_whitespace() && !matches!(c, ',' | ')')).into());
    };
    let mut value = String::new();
    let mut chars = text[1..].char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            c if c == quote => {
                *text = &text[i + 2..];
                return Ok(value);
            }
            '\\' if quote == '"' => value.extend(chars.next().map(|(_, c)| c)),
            c => value.push(c),
        }
    }
    Err(format!("a closing {quote} is missing"))
}

impl Element {
    fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let number = || value.parse::<f64>().ok().filter(|n| *n >= 0.0).ok_or_else(|| format!("\"{value}\" is not a width"));
        let colour = || settings::colour(value).ok_or_else(|| format!("\"{value}\" is not a colour like #1d2021"));
        let button = ["click", "middle", "right", "wheel-up", "wheel-down"].iter().position(|n| *n == key);
        match key {
            "text" => self.text = Some(value.into()),
            "width" => (self.min, self.max) = (Some(number()?), Some(number()?)),
            "min" => self.min = Some(number()?),
            "max" => self.max = Some(number()?),
            "bold" => self.bold = value == "true",
            "foreground" => self.foreground = Some(colour()?),
            "background" => self.background = Some(colour()?),
            "align" => {
                self.align = Some(match value {
                    "left" => Align::Left,
                    "centre" | "center" => Align::Centre,
                    "right" => Align::Right,
                    _ => return Err(format!("\"{value}\" is not left, centre or right")),
                });
            }
            _ => match button {
                Some(i) => {
                    language::parse(value, &BTreeMap::new()).map_err(|e| format!("{key}: {e}"))?;
                    self.actions.insert(i as u8 + 1, value.into());
                }
                None => return Err(format!("unknown setting \"{key}\"")),
            },
        }
        Ok(())
    }

    fn template(&self) -> String {
        match &self.text {
            Some(t) => t.clone(),
            None if matches!(self.name.as_str(), "space" | "text" | "button") => String::new(),
            None => format!("{{{}}}", self.name),
        }
    }
}

pub struct Tab {
    pub view: ViewId,
    pub text: String,
    pub current: bool,
}

/// What bars show.
pub struct Content<'a> {
    pub values: language::Variables<'a>,
    pub tabs: &'a [Tab],
    pub mode: Mode,
    pub url: &'a str,
}

/// What a click at some place does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub from: i32,
    pub to: i32,
    pub tab: Option<ViewId>,
    pub actions: BTreeMap<u8, String>,
}

pub struct Draw<'a> {
    pub settings: &'a Settings,
    pub measure: &'a dyn Fn(&str, bool) -> i32,
    pub width: i32,
}

struct Placed<'a> {
    element: &'a Element,
    text: String,
    width: i32,
    /// What it gets before others get more.
    least: i32,
}

impl Draw<'_> {
    fn characters(&self, n: f64) -> i32 {
        (n * f64::from((self.measure)("0", false))).round() as i32
    }

    /// One bar, as the given line of its area.
    pub fn bar(&self, bar: &Bar, line: i32, content: &Content) -> (Vec<Item>, Vec<Hit>) {
        let gap = self.characters(0.5).max(1);
        let placed: Vec<Placed> = bar.elements.iter().filter_map(|e| self.natural(e, gap, content)).collect();
        let widths = self.share(&placed);
        let (mut items, mut hits) = (Vec::new(), Vec::new());
        let mut x = 0;
        for (p, width) in placed.iter().zip(widths) {
            if width <= 0 {
                continue;
            }
            let e = p.element;
            let mut hit = Hit { from: x, to: x + width, tab: None, actions: e.actions.clone() };
            if e.name == "tabs" {
                self.tabs(content.tabs, line, x, width, &mut items, &mut hits, &e.actions);
            } else {
                let (foreground, background) = self.colours(e, content);
                if background >> 24 != 0 {
                    items.push(Item { line, x, width, background, ..Item::default() });
                }
                let (x, width) = (x + gap, width - 2 * gap);
                if e.name == "url" && e.text.is_none() && e.foreground.is_none() {
                    self.url(content.url, line, x, width, e.bold, &mut items);
                } else if !p.text.is_empty() && width > 0 {
                    items.push(Item { line, x, width, text: p.text.clone(), foreground, bold: e.bold, align: e.align.unwrap_or_default(), ..Item::default() });
                }
                if e.name == "url" {
                    hit.actions.entry(1).or_insert("prompt open {url}".into());
                }
                hits.push(hit);
            }
            x += width;
        }
        (items, hits)
    }

    fn colours(&self, e: &Element, content: &Content) -> (Colour, Colour) {
        let s = self.settings;
        let (foreground, background) = match (e.name.as_str(), content.mode) {
            ("mode", Mode::Insert | Mode::Pass) => (s.colour("color.mode.foreground"), s.colour("color.mode.insert")),
            ("mode", _) => (s.colour("color.mode.foreground"), s.colour("color.mode.other")),
            _ => (s.colour("color.bar.foreground"), 0),
        };
        (e.foreground.unwrap_or(foreground), e.background.unwrap_or(background))
    }

    /// An element with its text and the width it would like to have, unless it has nothing to show.
    fn natural<'a>(&self, element: &'a Element, gap: i32, content: &Content) -> Option<Placed<'a>> {
        let text = match element.name.as_str() {
            "tabs" | "space" => String::new(),
            "url" if element.text.is_none() => content.url.into(),
            // Not to be confused with the address of the page.
            "hover" if element.text.is_none() => (content.values)("hover").filter(|t| !t.is_empty()).map_or(String::new(), |t| format!("→ {t}")),
            _ => language::expand(&element.template(), content.values),
        };
        let needed = matches!(element.name.as_str(), "tabs" | "space") || element.weight.is_some() || element.min.is_some();
        if text.is_empty() && !needed {
            return None;
        }
        let natural = if text.is_empty() { 0 } else { (self.measure)(&text, element.bold) + 2 * gap };
        let min = element.min.map_or(0, |n| self.characters(n));
        let max = element.max.map_or(i32::MAX, |n| self.characters(n));
        let width = natural.min(max).max(min);
        // Long texts from the page must not hide where it is from.
        let least = match parts(content.url) {
            (before, host, _) if element.name == "url" && element.text.is_none() && !host.is_empty() => {
                let wide = (self.measure)(before, element.bold) + (self.measure)(host, element.bold) + 2 * gap;
                wide.min(self.width * 2 / 3).min(max)
            }
            _ => min,
        };
        Some(Placed { element, text, width, least })
    }

    /// Widths, so that the sum is at most that of the bar.
    fn share(&self, placed: &[Placed]) -> Vec<i32> {
        let mut widths: Vec<i32> = placed.iter().map(|p| if p.element.weight.is_none() { p.width } else { p.least }).collect();
        // If there is not enough space, the widest ones get less.
        let is_fixed = |i: &usize| placed[*i].element.weight.is_none();
        loop {
            let excess = widths.iter().fold(0_i32, |a, w| a.saturating_add(*w)) - self.width;
            let larger = (0..placed.len()).filter(|i| is_fixed(i) && widths[*i] > placed[*i].least).max_by_key(|i| widths[*i]);
            let (Some(i), 1..) = (larger, excess) else { break };
            let next = (0..placed.len()).filter(|o| is_fixed(o) && widths[*o] < widths[i]).map(|o| widths[o]).max().unwrap_or(0);
            widths[i] = (widths[i] - excess).max(next).max(placed[i].least).min(widths[i] - 1);
        }
        let fixed: i32 = (0..placed.len()).filter(is_fixed).map(|i| widths[i]).sum();
        let mut free = f64::from((self.width - fixed).max(0));
        let mut weight: f64 = placed.iter().filter_map(|p| p.element.weight).sum();
        // Elements that reach a limit leave the rest to the others.
        let mut open: Vec<usize> = (0..placed.len()).filter(|i| placed[*i].element.weight.is_some()).collect();
        loop {
            let limited = open.iter().copied().find_map(|i| {
                let e = placed[i].element;
                let share = free * e.weight.unwrap_or(1.0) / weight;
                let min = f64::from(placed[i].least);
                let max = e.max.map_or(f64::MAX, |n| f64::from(self.characters(n)));
                (share < min || share > max).then_some((i, share.min(max).max(min)))
            });
            let Some((i, width)) = limited else { break };
            widths[i] = width.round() as i32;
            free = (free - width).max(0.0);
            weight -= placed[i].element.weight.unwrap_or(1.0);
            open.retain(|o| *o != i);
        }
        let mut given = 0;
        let mut exact = 0.0;
        for i in open {
            exact += free * placed[i].element.weight.unwrap_or(1.0) / weight;
            widths[i] = exact.round() as i32 - given;
            given += widths[i];
        }
        let mut left = self.width;
        for w in &mut widths {
            *w = (*w).min(left);
            left -= *w;
        }
        widths
    }

    #[allow(clippy::too_many_arguments)]
    fn tabs(&self, tabs: &[Tab], line: i32, x: i32, width: i32, items: &mut Vec<Item>, hits: &mut Vec<Hit>, actions: &BTreeMap<u8, String>) {
        if tabs.is_empty() || width <= 0 {
            return;
        }
        let s = self.settings;
        let min = self.characters(s.number("tab.min")).clamp(1, width);
        let max = self.characters(s.number("tab.max")).max(min);
        let fitting = (width / min).max(1) as usize;
        let current = tabs.iter().position(|t| t.current).unwrap_or(0);
        // As many as possible, with the current one in the middle if there are more.
        let first = if tabs.len() <= fitting { 0 } else { current.saturating_sub(fitting / 2).min(tabs.len() - fitting) };
        let shown = &tabs[first..tabs.len().min(first + fitting)];
        let n = shown.len() as i32;
        let total = width.min(max.saturating_mul(n));
        let gap = self.characters(0.5).max(1);
        let align = if s.get("tab.align") == "centre" { Align::Centre } else { Align::Left };
        for (i, tab) in shown.iter().enumerate() {
            let (from, to) = (x + total * i as i32 / n, x + total * (i as i32 + 1) / n);
            let kind = if tab.current { "color.tab.current." } else { "color.tab." };
            let (foreground, background) = (s.colour(&format!("{kind}foreground")), s.colour(&format!("{kind}background")));
            items.push(Item { line, x: from, width: to - from - 1, background, ..Item::default() });
            items.push(Item { line, x: from + gap, width: (to - from - 1 - 2 * gap).max(0), text: tab.text.clone(), foreground, align, ..Item::default() });
            hits.push(Hit { from, to, tab: Some(tab.view), actions: actions.clone() });
        }
        hits.push(Hit { from: x + total, to: x + width, tab: None, actions: actions.clone() });
    }

    /// An address. Its host is always visible, or at least the end of it, which says whose it is.
    fn url(&self, url: &str, line: i32, x: i32, width: i32, bold: bool, items: &mut Vec<Item>) {
        let s = self.settings;
        let (before, host, after) = parts(url);
        let colour = if url.starts_with("http://") { "color.url.insecure" } else { "color.url.secure" };
        let (rest, colour) = (s.colour("color.url.rest"), s.colour(colour));
        let mut at = x;
        let end = x + width;
        let host_width = (self.measure)(host, bold);
        let mut before = before;
        if (self.measure)(before, bold) + host_width > width {
            before = "";
        }
        for (text, foreground, elide) in [(before, rest, Elide::End), (host, colour, Elide::Start), (after, rest, Elide::End)] {
            let natural = (self.measure)(text, bold);
            let width = natural.min(end - at);
            if text.is_empty() || width <= 0 {
                continue;
            }
            items.push(Item { line, x: at, width, text: text.into(), foreground, bold, elide, ..Item::default() });
            at += width;
        }
    }
}

/// An address in three parts, with the host in the middle. Without a host, everything is there.
pub fn parts(url: &str) -> (&str, &str, &str) {
    let Some(start) = url.find("://").map(|i| i + 3) else { return ("", url, "") };
    let end = url[start..].find(['/', '?', '#']).map_or(url.len(), |i| start + i);
    // Names of users in addresses only serve to deceive.
    let start = url[start..end].rfind('@').map_or(start, |i| start + i + 1);
    let scheme = url.find("://").map_or(0, |i| i + 3);
    let (host, after) = (&url[start..end], &url[end..]);
    (&url[..scheme], host, if after == "/" { "" } else { after })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure(text: &str, _: bool) -> i32 {
        text.chars().count() as i32 * 10
    }

    fn values(name: &str) -> Option<String> {
        let value = match name {
            "title" => "A page",
            "scroll" => "50%",
            "url" => "https://a.example/",
            _ => "",
        };
        Some(value.into())
    }

    fn show(text: &str, width: i32, tabs: &[Tab], url: &str) -> (Vec<String>, Vec<Hit>) {
        let settings = Settings::default();
        let draw = Draw { settings: &settings, measure: &measure, width };
        let bar = parse("top", None, text).unwrap();
        let (items, hits) = draw.bar(&bar, 0, &Content { values: &values, tabs, mode: Mode::Normal, url });
        (items.iter().filter(|i| !i.text.is_empty()).map(|i| format!("{}+{} {}", i.x, i.width, i.text)).collect(), hits)
    }

    fn tabs(n: u32, current: u32) -> Vec<Tab> {
        (1..=n).map(|i| Tab { view: i, text: format!("t{i}"), current: i == current }).collect()
    }

    #[test]
    fn syntax() {
        let b = parse("bottom", Some("2"), r#"tabs*2 space* button( text="a, \"b\" (c)" ,click='js x = "1"', bold, width=5) title(min=3,max=9,align=right,foreground=#fff)"#).unwrap();
        assert_eq!((b.edge, b.tabs, b.elements.len()), (Edge::Bottom, 2, 4));
        assert_eq!((b.elements[0].weight, b.elements[1].weight), (Some(2.0), Some(1.0)));
        let e = &b.elements[2];
        assert_eq!((e.text.as_deref(), e.bold, e.min, e.max), (Some("a, \"b\" (c)"), true, Some(5.0), Some(5.0)));
        assert_eq!(e.actions[&1], "js x = \"1\"");
        for (text, error) in [
            ("", "needs elements"),
            ("titel", "maybe you meant \"title\""),
            ("title(", "closing )"),
            ("title(max=x)", "not a width"),
            ("title(click=bakc)", "maybe you meant \"back\""),
            ("title(colour=#fff)", "unknown setting"),
            ("title)x", "unexpected"),
            ("button(text=\"x)", "closing \""),
            ("Title", "unknown element"),
        ] {
            let found = parse("top", None, text).unwrap_err();
            assert!(found.contains(error), "{text}: {found}");
        }
        assert!(parse("left", None, "url").is_err() && parse("top", Some("x"), "url").is_err());
    }

    #[test]
    fn free_space_is_shared() {
        // Empty elements take no space, texts have half a character on both sides.
        assert_eq!(show("mode title space* scroll", 400, &[], "").0, ["5+60 A page", "365+30 50%"]);
        assert_eq!(show("title*3 scroll*", 400, &[], "").0, ["5+290 A page", "305+90 50%"]);
        assert_eq!(show("title*3(max=10) scroll*", 400, &[], "").0, ["5+90 A page", "105+290 50%"]);
        assert_eq!(show("title scroll(width=10,align=right)", 400, &[], "").0, ["5+60 A page", "75+90 50%"]);
        // Too narrow: the widest ones get less.
        assert_eq!(show("title scroll", 90, &[], "").0, ["5+40 A page", "55+30 50%"]);
        assert_eq!(show("title scroll(width=8)", 90, &[], "").0, ["15+70 50%"]);
    }

    /// A page can be a single link to somewhere else.
    #[test]
    fn links_do_not_hide_the_address() {
        let long = format!("https://www.bank.example/{}", "x".repeat(500));
        let hover = |name: &str| if name == "hover" { Some(long.clone()) } else { values(name) };
        let settings = Settings::default();
        for text in ["mode url* hover scroll", "hover url* title scroll", "hover title scroll url", "hover(min=5) url(max=50) scroll", "hover* url* scroll"] {
            for width in [300, 500, 900] {
                let draw = Draw { settings: &settings, measure: &measure, width };
                let (items, _) = draw.bar(&parse("top", None, text).unwrap(), 0, &Content { values: &hover, tabs: &[], mode: Mode::Normal, url: "https://evil.example/" });
                let host = items.iter().find(|i| i.text == "evil.example").unwrap_or_else(|| panic!("{text} {width}: {items:?}"));
                assert!(host.width >= 120 && host.x + host.width <= width, "{text} {width}: {host:?}");
                let link = items.iter().find(|i| i.text.contains("bank.example")).unwrap();
                assert!(link.text.starts_with("→ "));
            }
        }
    }

    #[test]
    fn the_host_stays_visible() {
        let url = "https://login.bank.example/path?q";
        assert_eq!(show("url*", 400, &[], url).0, ["5+80 https://", "85+180 login.bank.example", "265+70 /path?q"]);
        assert_eq!(show("url*", 210, &[], url).0, ["5+180 login.bank.example", "185+20 /path?q"]);
        assert_eq!(show("url*", 110, &[], url).0, ["5+100 login.bank.example"]);
        assert_eq!(parts("https://good.example@evil.example/"), ("https://", "evil.example", ""));
        assert_eq!(parts("browser:help"), ("", "browser:help", ""));
        let hits = show("url*", 400, &[], url).1;
        assert_eq!(hits[0].actions[&1], "prompt open {url}");
    }

    #[test]
    fn tabs_share_the_bar() {
        let (items, hits) = show("tabs*", 300, &tabs(3, 2), "");
        assert_eq!(items, ["5+89 t1", "105+89 t2", "205+89 t3"]);
        assert_eq!(hits.iter().map(|h| h.tab).collect::<Vec<_>>(), [Some(1), Some(2), Some(3), None]);
        // At least eight characters each, so three of them fit.
        let shown = |current| show("tabs*", 240, &tabs(9, current), "").1.iter().filter_map(|h| h.tab).collect::<Vec<_>>();
        assert_eq!((shown(1), shown(5), shown(9)), (vec![1, 2, 3], vec![4, 5, 6], vec![7, 8, 9]));
    }
}
