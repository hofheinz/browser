//! Bars: lines of text around the page. Reads their description, and decides what is where.

use crate::backend::{Align, Colour, Elide, Item, ViewId};
use crate::keys::Mode;
use crate::language::{self, Piece};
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
    /// In characters, on both sides.
    padding: Option<f64>,
    bold: bool,
    /// Only the host of an address.
    bold_host: bool,
    foreground: Option<Colour>,
    background: Option<Colour>,
    /// Commands by mouse button.
    actions: BTreeMap<u8, String>,
}

/// Every element, and what its value is. The first ones are not just texts.
pub const ELEMENTS: &[&str] = &[
    "tabs",
    "url",
    "space",
    "text",
    "button",
    "title",
    "host",
    "mode",
    "keys",
    "hover",
    "scroll",
    "zoom",
    "progress",
    "found",
    "blocked",
    "javascript",
    "cookies",
    "trusted",
    "audio",
    "private",
    "index",
    "total",
    "message",
    "downloads",
    "sync",
    "version",
];

fn is_element(name: &str) -> bool {
    ELEMENTS.contains(&name)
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
        return Err(match crate::commands::similar_to(whole, ELEMENTS.iter().copied()) {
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
            "padding" => self.padding = Some(number()?),
            "bold" => match value {
                "host" if self.name == "url" => self.bold_host = true,
                "true" | "false" => self.bold = value == "true",
                _ => return Err(format!("\"{value}\" is not true or false")),
            },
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

    /// What to show of the address of the page, for `url`. A text that leaves out the host is a text
    /// like any other.
    fn address(&self, content: &Content) -> Option<Address> {
        if self.name != "url" {
            return None;
        }
        let (before, host, after) = parts(content.url);
        let all = format!("{before}{host}{after}");
        let text = self.text.as_deref().unwrap_or("{url}");
        let Label(pieces) = Label::new(text, &|name| match name {
            // With the port, and for pages without a host everything.
            "host" => Some(host.into()),
            "url" => Some(all.clone()),
            _ => (content.values)(name),
        });
        let (i, found) = pieces.iter().enumerate().find(|(_, p)| matches!(p.name.as_str(), "url" | "host"))?;
        let join = |pieces: &[Piece]| pieces.iter().map(|p| p.text.as_str()).collect::<String>();
        let (mut left, mut right) = (join(&pieces[..i]), join(&pieces[i + 1..]));
        let mut host = host.to_string();
        if found.name == "host" {
            host.clone_from(&found.text);
        } else {
            // No format can make it so short that the host is missing.
            let after = found.text.strip_prefix(&format!("{before}{host}")).unwrap_or(after);
            left += before;
            right.insert_str(0, after);
        }
        Some(Address { only_scheme: left == before, before: left, host, after: right })
    }

    fn template(&self) -> String {
        match &self.text {
            Some(t) => t.clone(),
            None if matches!(self.name.as_str(), "space" | "text" | "button") => String::new(),
            None => format!("{{{}}}", self.name),
        }
    }
}

/// A text with values. If there is not enough space for it, they get shorter, and not what is around
/// them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Label(Vec<Piece>);

impl Label {
    pub fn new(template: &str, values: language::Variables) -> Self {
        // A title can have several lines.
        let in_one_line = |name: &str| values(name).map(|v| v.split_whitespace().collect::<Vec<_>>().join(" "));
        let mut pieces = language::pieces(template, &in_one_line);
        // A value without content takes one of the spaces around it with it.
        for i in 0..pieces.len() {
            if !is_value(&pieces[i]) || !pieces[i].text.is_empty() {
                continue;
            }
            let before = (0..i).rev().find(|j| !pieces[*j].text.is_empty());
            let after = (i + 1..pieces.len()).find(|j| !pieces[*j].text.is_empty());
            let is_free = |j: Option<usize>, end: fn(&str) -> Option<char>| j.is_none_or(|j| !is_value(&pieces[j]) && end(&pieces[j].text) == Some(' '));
            if is_free(before, |t| t.chars().next_back()) && is_free(after, |t| t.chars().next()) {
                match (before, after) {
                    (_, Some(j)) => pieces[j].text.remove(0).to_string(),
                    (Some(j), None) => pieces[j].text.pop().map_or(String::new(), String::from),
                    (None, None) => String::new(),
                };
            }
        }
        let has_content = pieces.iter().any(|p| !p.text.trim().is_empty()) || !pieces.iter().any(is_value);
        Self(if has_content { pieces } else { Vec::new() })
    }

    pub fn whole(&self) -> String {
        self.0.iter().map(|p| p.text.as_str()).collect()
    }

    /// As much as there is space for.
    fn fit(&self, width: i32, measure: &dyn Fn(&str) -> i32) -> (String, Elide) {
        let whole = self.whole();
        let mut texts: Vec<String> = self.0.iter().map(|p| p.text.clone()).collect();
        let last = self.0.iter().filter(|p| !p.text.is_empty()).map(|p| p.name.as_str()).collect::<Vec<_>>();
        if let [name] = last[..] {
            return (whole, if language::is_whose(name) { Elide::Start } else { Elide::End });
        }
        if measure(&whole) <= width {
            return (whole, Elide::End);
        }
        let mut widths: Vec<i32> = texts.iter().map(|t| measure(t)).collect();
        // What says whose page it is only gets shorter if nothing else can.
        for is_whose in [false, true] {
            let all: Vec<usize> = (0..texts.len()).filter(|i| is_value(&self.0[*i]) && language::is_whose(&self.0[*i].name) == is_whose).collect();
            let excess = widths.iter().sum::<i32>() - width;
            // None of them can be wider than this. So the widest ones get shorter, until the next one is as wide.
            let sum = |most: i32| all.iter().map(|i| widths[*i].min(most)).sum::<i32>();
            let wanted = sum(i32::MAX) - excess;
            let (mut most, mut too_much) = (0, all.iter().map(|i| widths[*i]).max().unwrap_or(0) + 1);
            while most + 1 < too_much {
                let n = i32::midpoint(most, too_much);
                if sum(n) <= wanted { most = n } else { too_much = n }
            }
            for i in all {
                if most < widths[i] {
                    texts[i] = shorter(&texts[i], is_whose, most, measure);
                    widths[i] = measure(&texts[i]);
                }
            }
        }
        let text = texts.concat();
        // Not even the rest fits.
        if measure(&text) > width { (whole, Elide::End) } else { (text, Elide::End) }
    }
}

fn is_value(piece: &Piece) -> bool {
    !piece.name.is_empty()
}

/// The beginning or the end of a text, with a sign that something is missing.
fn shorter(text: &str, from_end: bool, width: i32, measure: &dyn Fn(&str) -> i32) -> String {
    // Spaces that fill it up.
    let text = text.trim();
    if measure(text) <= width {
        return text.into();
    }
    let chars: Vec<char> = text.chars().collect();
    let part = |n: usize| match from_end {
        true => format!("…{}", chars[chars.len() - n..].iter().collect::<String>().trim_start()),
        false => format!("{}…", chars[..n].iter().collect::<String>().trim_end()),
    };
    let (mut fits, mut too_long) = (0, chars.len());
    while fits + 1 < too_long {
        let n = usize::midpoint(fits, too_long);
        if measure(&part(n)) <= width { fits = n } else { too_long = n }
    }
    if fits == 0 && measure("…") > width { String::new() } else { part(fits) }
}

pub struct Tab {
    pub view: ViewId,
    pub text: Label,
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

/// How much is free on both sides of texts, unless an element has its own.
pub fn side_padding(settings: &Settings, measure: &dyn Fn(&str, bool) -> i32) -> i32 {
    (settings.number("bar.side-padding") * f64::from(measure("0", false))).round() as i32
}

/// An address as a bar shows it, and where its host is in there.
#[derive(Debug, PartialEq)]
struct Address {
    before: String,
    host: String,
    after: String,
    /// Before the host is nothing else, so half of it would say the wrong thing.
    only_scheme: bool,
}

struct Placed<'a> {
    element: &'a Element,
    text: Label,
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
        let placed: Vec<Placed> = bar.elements.iter().filter_map(|e| self.natural(e, content)).collect();
        let widths = self.share(&placed);
        let (mut items, mut hits) = (Vec::new(), Vec::new());
        let mut x = 0;
        for (p, width) in placed.iter().zip(widths) {
            if width <= 0 {
                continue;
            }
            let (e, gap) = (p.element, self.padding(p.element));
            let mut hit = Hit { from: x, to: x + width, tab: None, actions: e.actions.clone() };
            if e.name == "tabs" {
                self.tabs(content.tabs, line, x, width, gap, &mut items, &mut hits, &e.actions);
            } else {
                let (foreground, background) = self.colours(e, content);
                if background >> 24 != 0 {
                    items.push(Item { line, x, width, background, ..Item::default() });
                }
                let (x, width) = (x + gap, width - 2 * gap);
                if let Some(address) = e.address(content) {
                    self.url(e, &address, content.url, line, x, width, &mut items);
                } else if width > 0 {
                    let (text, elide) = p.text.fit(width, &|t| (self.measure)(t, e.bold));
                    items.push(Item { line, x, width, text, foreground, bold: e.bold, align: e.align.unwrap_or_default(), elide, ..Item::default() });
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

    fn padding(&self, e: &Element) -> i32 {
        e.padding.map_or_else(|| side_padding(self.settings, self.measure), |n| self.characters(n))
    }

    /// An element with its text and the width it would like to have, unless it has nothing to show.
    fn natural<'a>(&self, element: &'a Element, content: &Content) -> Option<Placed<'a>> {
        let gap = self.padding(element);
        let address = element.address(content);
        let text = match element.name.as_str() {
            "tabs" | "space" => Label::default(),
            _ if address.is_some() => Label::new("{url}", &|_| Some(content.url.into())),
            // Not to be confused with the address of the page.
            "hover" if element.text.is_none() => Label::new(if (content.values)("hover").is_some_and(|t| !t.is_empty()) { "→ {hover}" } else { "" }, content.values),
            _ => Label::new(&element.template(), content.values),
        };
        let whole = text.whole();
        let needed = matches!(element.name.as_str(), "tabs" | "space") || element.weight.is_some() || element.min.is_some();
        if whole.is_empty() && !needed {
            return None;
        }
        let host_width = |a: &Address| (self.measure)(&a.host, element.bold || element.bold_host);
        let natural = match &address {
            _ if whole.is_empty() => 0,
            Some(a) => (self.measure)(&a.before, element.bold) + host_width(a) + (self.measure)(&a.after, element.bold) + 2 * gap,
            None => (self.measure)(&whole, element.bold) + 2 * gap,
        };
        let min = element.min.map_or(0, |n| self.characters(n));
        let max = element.max.map_or(i32::MAX, |n| self.characters(n));
        let width = natural.min(max).max(min);
        // Long texts from the page must not hide where it is from.
        let least = match &address {
            Some(a) if !a.host.is_empty() => {
                let before = if a.only_scheme { (self.measure)(&a.before, element.bold) } else { 0 };
                (before + host_width(a) + 2 * gap).min(self.width * 2 / 3).min(max)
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
    fn tabs(&self, tabs: &[Tab], line: i32, x: i32, width: i32, gap: i32, items: &mut Vec<Item>, hits: &mut Vec<Hit>, actions: &BTreeMap<u8, String>) {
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
        let between = s.number("tab.gap") as i32;
        let align = if s.get("tab.align") == "centre" { Align::Centre } else { Align::Left };
        for (i, tab) in shown.iter().enumerate() {
            let (from, to) = (x + total * i as i32 / n, x + total * (i as i32 + 1) / n);
            let kind = if tab.current { "color.tab.current." } else { "color.tab." };
            let (foreground, background) = (s.colour(&format!("{kind}foreground")), s.colour(&format!("{kind}background")));
            let wide = (to - from - between).max(0);
            items.push(Item { line, x: from, width: wide, background, ..Item::default() });
            let free = (wide - 2 * gap).max(0);
            let (text, elide) = tab.text.fit(free, &|t| (self.measure)(t, false));
            items.push(Item { line, x: from + gap, width: free, text, foreground, align, elide, ..Item::default() });
            hits.push(Hit { from, to, tab: Some(tab.view), actions: actions.clone() });
        }
        hits.push(Hit { from: x + total, to: x + width, tab: None, actions: actions.clone() });
    }

    /// An address. Its host is always visible, or at least the end of it, which says whose it is.
    #[allow(clippy::too_many_arguments)]
    fn url(&self, e: &Element, address: &Address, url: &str, line: i32, x: i32, width: i32, items: &mut Vec<Item>) {
        let s = self.settings;
        let colour = if url.starts_with("http://") { "color.url.insecure" } else { "color.url.secure" };
        let (rest, colour) = (e.foreground.unwrap_or(s.colour("color.url.rest")), s.colour(colour));
        let mut at = x;
        let end = x + width;
        let bold_host = e.bold || e.bold_host;
        let free = width - (self.measure)(&address.host, bold_host);
        let (mut before, host, after) = (address.before.as_str(), address.host.as_str(), address.after.as_str());
        if (self.measure)(before, e.bold) > free && (address.only_scheme || free < self.characters(4.0)) {
            before = "";
        }
        for (text, foreground, elide, bold, most) in [(before, rest, Elide::End, e.bold, free), (host, colour, Elide::Start, bold_host, width), (after, rest, Elide::End, e.bold, width)] {
            let width = (self.measure)(text, bold).min(end - at).min(most);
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
        show_with(&Settings::default(), text, width, tabs, url)
    }

    fn show_with(settings: &Settings, text: &str, width: i32, tabs: &[Tab], url: &str) -> (Vec<String>, Vec<Hit>) {
        let draw = Draw { settings, measure: &measure, width };
        let bar = parse("top", None, text).unwrap();
        let (items, hits) = draw.bar(&bar, 0, &Content { values: &values, tabs, mode: Mode::Normal, url });
        (items.iter().filter(|i| !i.text.is_empty()).map(|i| format!("{}+{} {}", i.x, i.width, i.text)).collect(), hits)
    }

    fn tabs(n: u32, current: u32) -> Vec<Tab> {
        (1..=n).map(|i| Tab { view: i, text: Label::new(&format!("t{i}"), &values), current: i == current }).collect()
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
            ("title(padding=x)", "not a width"),
            ("title(bold=host)", "not true or false"),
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
    fn values_get_shorter() {
        let fit = |template: &str, width: i32| {
            let values = |name: &str| {
                let value = match name {
                    "index" => "1",
                    "audio" => "[sound]",
                    "title" => "A very\n long title",
                    "host" => "login.bank.example",
                    "empty" => "",
                    _ => return None,
                };
                Some(value.to_string())
            };
            Label::new(template, &values).fit(width * 10, &|t| measure(t, false)).0
        };
        assert_eq!(fit("  {title}  ", 30), "  A very long title  ");
        assert_eq!(fit("  {title}  ", 14), "  A very lo…  ");
        assert_eq!(fit("  {title}  ", 11), "  A very…  ");
        assert_eq!(fit("  {title}  ", 5), "  …  ");
        assert_eq!(fit("  {title}  ", 4), "    ");
        // Not even the rest fits.
        assert_eq!(fit("  {title}  ", 3), "  A very long title  ");
        // The longest one first, and then both.
        assert_eq!(fit("{index}: {audio} {title}", 20), "1: [sound] A very l…");
        assert_eq!(fit("{index}: {audio} {title}", 12), "1: [so… A v…");
        // Who it is comes last, and then its end is left.
        assert_eq!(fit("{title} ({host})", 25), "A v… (login.bank.example)");
        assert_eq!(fit("{title} ({host})", 17), " (….bank.example)");
        // What only fills it up goes before anything else.
        assert_eq!((fit("[{title:22}]", 24), fit("[{title:22}]", 20)), ("[A very long title     ]".into(), "[A very long title]".into()));
        // Values without content leave no gaps, but all other spaces stay.
        for (template, wanted) in [
            ("{index}: {empty} {title}", "1: A very long title"),
            ("{empty} {empty} {index}", "1"),
            ("{index} {empty} {empty}", "1"),
            (" {empty} {index}  {empty}  ", " 1   "),
            ("[{empty}] {index}{empty} x", "[] 1 x"),
            (" {empty} ", ""),
            ("{empty}", ""),
            ("  ", "  "),
            ("{unknown} {empty}", "{unknown}"),
        ] {
            assert_eq!(fit(template, 90), wanted, "{template}");
        }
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

    #[test]
    fn free_on_both_sides() {
        let mut s = Settings::default();
        let show = |s: &Settings, text: &str, width, n| show_with(s, text, width, &tabs(n, 1), "https://a.example/x").0;
        assert_eq!(show(&s, "title(padding=0) scroll(padding=2)", 400, 0), ["0+60 A page", "80+30 50%"]);
        s.set("bar.side-padding", "0").unwrap();
        assert_eq!(show(&s, "title scroll", 400, 0), ["0+60 A page", "60+30 50%"]);
        assert_eq!(show(&s, "url*", 400, 0), ["0+80 https://", "80+90 a.example", "170+20 /x"]);
        assert_eq!(show(&s, "tabs*", 300, 3), ["0+99 t1", "100+99 t2", "200+99 t3"]);
        assert_eq!(show(&s, "tabs*(padding=1)", 300, 3), ["10+79 t1", "110+79 t2", "210+79 t3"]);
        s.set("tab.gap", "0").unwrap();
        s.set("bar.side-padding", "1.5").unwrap();
        assert_eq!(show(&s, "tabs*", 300, 3), ["15+70 t1", "115+70 t2", "215+70 t3"]);
    }

    #[test]
    fn formats_of_addresses() {
        let show = |text: &str, width, url: &str| {
            let settings = Settings::default();
            let draw = Draw { settings: &settings, measure: &measure, width };
            let (items, _) = draw.bar(&parse("top", None, text).unwrap(), 0, &Content { values: &values, tabs: &[], mode: Mode::Normal, url });
            let role = |i: &Item| match i.foreground {
                c if c == settings.colour("color.url.secure") => "+",
                c if c == settings.colour("color.url.insecure") => "!",
                c if c == settings.colour("color.url.rest") => "",
                _ => "?",
            };
            let text = |i: &Item| format!("{}{}{}", role(i), if i.bold { "*" } else { "" }, i.text);
            items.iter().filter(|i| !i.text.is_empty()).map(|i| (text(i), i.width / 10)).collect::<Vec<_>>()
        };
        let texts = |text: &str, url: &str| show(text, 900, url).into_iter().map(|(t, _)| t).collect::<Vec<_>>().join("|");
        let url = "https://a.example:8080/x?y#z";
        assert_eq!(texts("url*", url), "https://|+a.example:8080|/x?y#z");
        assert_eq!(texts("url*(text=\"{host}\")", url), "+a.example:8080");
        assert_eq!(texts("url(text=\"{host}{url}\",bold=host)", "http://a.example/"), "!*a.example|http://a.example");
        assert_eq!(texts("url(text=\"[{scroll}] {url} {title}\")", url), "[50%] https://|+a.example:8080|/x?y#z A page");
        assert_eq!(texts("url*(text=\"{host} - {title}\",bold)", "browser:help"), "!*browser:help|* - A page".replace('!', "+"));
        assert_eq!(texts("url(text=\"{title}\")", url), "?A page");
        // Less space: first the rest goes, then what is before the host, but never the host.
        let text = "url*(text=\"{title} {host}{url}\")";
        assert_eq!(show(text, 290, "https://bank.example/"), [("A page ".into(), 7), ("+bank.example".into(), 12), ("https://bank.example".into(), 9)]);
        assert_eq!(show(text, 180, "https://bank.example/"), [("A page ".into(), 5), ("+bank.example".into(), 12)]);
        assert_eq!(show(text, 150, "https://bank.example/"), [("+bank.example".into(), 12), ("https://bank.example".into(), 2)]);
        assert_eq!(show(text, 100, "https://bank.example/"), [("+bank.example".into(), 9)]);
        // Half a scheme would be wrong.
        assert_eq!(show("url*", 180, "https://bank.example/abcdef"), [("+bank.example".into(), 12), ("/abcdef".into(), 5)]);
    }

    /// A page can be a single link to somewhere else.
    #[test]
    fn links_do_not_hide_the_address() {
        let long = format!("https://www.bank.example/{}", "x".repeat(500));
        let hover = |name: &str| if name == "hover" { Some(long.clone()) } else { values(name) };
        let settings = Settings::default();
        for text in ["mode url* hover scroll", "hover url* title scroll", "hover title scroll url", "hover(min=5) url(max=50) scroll", "hover* url* scroll", "hover title url(text=\"{host} {hover}\") scroll", "hover url*(text=\"{hover} {url}\")"] {
            for width in [300, 500, 900] {
                let draw = Draw { settings: &settings, measure: &measure, width };
                let (items, _) = draw.bar(&parse("top", None, text).unwrap(), 0, &Content { values: &hover, tabs: &[], mode: Mode::Normal, url: "https://evil.example/" });
                let host = items.iter().find(|i| i.text == "evil.example").unwrap_or_else(|| panic!("{text} {width}: {items:?}"));
                assert!(host.width >= 120 && host.x + host.width <= width, "{text} {width}: {host:?}");
                let link = items.iter().find(|i| i.text.starts_with("→ ") && (width < 900 || i.text.contains("bank.example")));
                assert!(link.is_some(), "{text} {width}: {items:?}");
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
