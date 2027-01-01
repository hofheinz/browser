//! The name of the browser, and its manual: Markdown files next to this directory, which can be read on GitHub as they are. Here
//! they become manpages, and pages for the browser itself. Settings and commands are explained only
//! there; tests of the browser compare that with what really exists.
//!
//! Only a small part of Markdown is understood:
//!
//! - `# name(1): what it is about`, `## Section`, `### Subsection`, and ``### `entry` `` for
//!   something that can be looked up by its name,
//! - paragraphs, lists with `-`, tables with two columns, and blocks of code between ```` ``` ````,
//! - `` `code` ``, `*emphasis*`, `[text](address)`, and `\` before a character that means nothing.

use std::sync::LazyLock;

/// The name for people.
pub const TITLE: &str = env!("TITLE");
/// The name of the program, its directories and its manpages: the same in small letters, with `-`
/// instead of spaces.
pub const PROGRAM: &str = env!("PROGRAM");

macro_rules! pages {
    ($($file:literal),*) => { &[$(include_str!(concat!("../", $file))),*] };
}

const TEXTS: &[&str] = pages![
    "browser.1.md",
    "browser.5.md",
    "browser-settings.5.md",
    "browser-commands.5.md",
    "browser-sites.5.md",
    "browser-forms.5.md",
    "browser-sync.7.md",
    "browser-bookmarks.1.md"
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Span {
    Plain(String),
    Code(String),
    Emphasis(String),
    Link { text: String, to: String },
}

pub type Text = Vec<Span>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Section(String),
    Subsection(String),
    /// The name of something, and how it is used, if that is more than the name.
    Entry(String, Option<String>),
    Paragraph(Text),
    List(Vec<Text>),
    Table(Vec<(Text, Text)>),
    /// The word after the quotes, and the lines.
    Code(String, String),
}

#[derive(Debug)]
pub struct Page {
    /// As in the name of its file here. What is shown is [`Page::name`].
    file: String,
    pub section: u8,
    /// What it is about, without a dot at the end.
    pub about: String,
    pub blocks: Vec<Block>,
}

static PAGES: LazyLock<Vec<Page>> = LazyLock::new(|| TEXTS.iter().map(|t| parse(t)).collect());

pub fn pages() -> &'static [Page] {
    &PAGES
}

fn linked(to: &str) -> Option<&'static Page> {
    PAGES.iter().find(|p| p.is_at(to))
}

/// A page by its name in the browser.
pub fn find(id: &str) -> Option<&'static Page> {
    PAGES.iter().find(|p| p.id() == id)
}

impl Page {
    /// `settings` for browser-settings(5), and `browser` or `config` for the two without a name of their own.
    pub fn id(&self) -> &str {
        match (self.file.strip_prefix("browser-"), self.section) {
            (Some(name), _) => name,
            (None, 5) => "config",
            (None, _) => &self.file,
        }
    }

    pub fn name(&self) -> String {
        with_name(&self.file, PROGRAM)
    }

    /// What `:help` calls it. There, `settings` and `sync` could also be something else.
    pub fn topic(&self) -> String {
        if self.id() == "config" { "config".into() } else { self.name() }
    }

    pub fn title(&self) -> String {
        format!("{}({})", self.name(), self.section)
    }

    /// The file for `man`.
    pub fn file(&self) -> String {
        format!("{}.{}", self.name(), self.section)
    }

    /// Whether a link leads to it.
    fn is_at(&self, to: &str) -> bool {
        to.strip_suffix(".md").and_then(|t| t.rsplit_once('.')).is_some_and(|(f, s)| f == self.file && s == self.section.to_string())
    }

    /// Everything that can be looked up, in the order of the page.
    pub fn entries(&self) -> impl Iterator<Item = Entry<'_>> {
        self.blocks.iter().enumerate().filter_map(|(i, b)| {
            let Block::Entry(name, usage) = b else { return None };
            let after = &self.blocks[i + 1..];
            let end = after.iter().position(|b| matches!(b, Block::Section(_) | Block::Subsection(_) | Block::Entry(..))).unwrap_or(after.len());
            Some(Entry { name, usage: usage.as_deref().unwrap_or(name), blocks: &after[..end] })
        })
    }

    pub fn entry(&self, name: &str) -> Option<Entry<'_>> {
        self.entries().find(|e| e.name == name)
    }

    /// What is below a heading, with everything in it.
    pub fn section(&self, title: &str) -> &[Block] {
        let Some(start) = self.blocks.iter().position(|b| *b == Block::Section(title.into())) else { return &[] };
        let after = &self.blocks[start + 1..];
        &after[..after.iter().position(|b| matches!(b, Block::Section(_))).unwrap_or(after.len())]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Entry<'a> {
    pub name: &'a str,
    pub usage: &'a str,
    pub blocks: &'a [Block],
}

impl Entry<'_> {
    /// The nth paragraph without markup, counted from 0.
    pub fn paragraph(&self, n: usize) -> Option<String> {
        self.blocks.iter().filter_map(|b| if let Block::Paragraph(t) = b { Some(plain(t)) } else { None }).nth(n)
    }

    /// The first sentence of the nth paragraph, without the dot.
    pub fn summary(&self, n: usize) -> String {
        let paragraph = self.paragraph(n).unwrap_or_default();
        let end = paragraph.find(". ").unwrap_or(paragraph.len());
        paragraph[..end].trim_end_matches(['.', ':']).into()
    }
}

/// A text without its markup.
pub fn plain(text: &[Span]) -> String {
    let part = |s: &Span| match s {
        Span::Plain(t) | Span::Code(t) | Span::Emphasis(t) | Span::Link { text: t, .. } => t.replace('\n', " "),
    };
    text.iter().map(part).collect()
}

/// The entry for menus.
pub fn desktop_entry() -> String {
    let template = include_str!("../../packaging/browser.desktop");
    let lines = template.lines().map(|l| match l.split_once('=') {
        Some(("Name", _)) => format!("Name={TITLE}\n"),
        Some((key @ ("Exec" | "Icon" | "StartupWMClass"), value)) => format!("{key}={}\n", with_name(value, PROGRAM)),
        _ => format!("{l}\n"),
    });
    lines.collect()
}

// ---- Reading ----

/// Code and names in the manual are written as if the program was called `browser`. That stays the
/// name of its own pages, such as `browser:help`.
fn with_name(text: &str, name: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("browser") {
        let (before, after) = (&rest[..i], &rest[i + "browser".len()..]);
        let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let is_word = !before.ends_with(|c| is_part(c) || c == '-') && !after.starts_with(|c| is_part(c) || c == ':');
        out += before;
        out += if is_word { name } else { "browser" };
        rest = after;
    }
    out + rest
}

fn spans(text: &str) -> Text {
    let mut all = Text::new();
    let mut now = String::new();
    let mut rest = text;
    // What is before a character, and what is after it.
    let until = |text: &str, end: char| text.find(end).map(|i| (text[..i].to_string(), text[i + end.len_utf8()..].to_string()));
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        let found = match c {
            '`' => until(after, '`').map(|(t, r)| (Span::Code(with_name(&t.replace('\n', " "), PROGRAM)), r)),
            '*' => until(after, '*').map(|(t, r)| (Span::Emphasis(t), r)),
            '[' => until(after, ']').and_then(|(text, r)| {
                let (to, r) = until(r.strip_prefix('(')?, ')')?;
                Some((Span::Link { text, to }, r))
            }),
            _ => None,
        };
        if let Some((span, after)) = found {
            if !now.is_empty() {
                all.push(Span::Plain(std::mem::take(&mut now)));
            }
            all.push(span);
            rest = &rest[rest.len() - after.len()..];
            continue;
        }
        rest = after;
        match rest.chars().next() {
            Some(next) if c == '\\' => {
                now.push(next);
                rest = &rest[next.len_utf8()..];
            }
            _ => now.push(c),
        }
    }
    if !now.is_empty() {
        all.push(Span::Plain(now));
    }
    all
}

fn parse(text: &str) -> Page {
    let (title, text) = text.split_once('\n').unwrap_or((text, ""));
    let (title, about) = title.trim_start_matches("# ").split_once(": ").expect("# name(1): what it is about");
    let (name, section) = title.trim_end_matches(')').split_once('(').expect("name(1)");
    let mut page = Page { file: name.into(), section: section.parse().expect("a number"), about: about.into(), blocks: Vec::new() };
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        if line.is_empty() {
            continue;
        }
        let mut more = |line: &str, belongs: fn(&str) -> bool| {
            let mut text = line.to_string();
            while let Some(next) = lines.next_if(|l| belongs(l)) {
                text.push('\n');
                text += next.trim_start();
            }
            text
        };
        let block = if let Some(title) = line.strip_prefix("## ") {
            Block::Section(title.into())
        } else if let Some(title) = line.strip_prefix("### ") {
            match title.strip_prefix('`').and_then(|t| t.strip_suffix('`')) {
                Some(name) => Block::Entry(with_name(name, PROGRAM), None),
                None => Block::Subsection(title.into()),
            }
        } else if let Some(word) = line.strip_prefix("```") {
            let code = lines.by_ref().take_while(|l| !l.starts_with("```")).map(|l| format!("{}\n", with_name(l, PROGRAM))).collect();
            Block::Code(word.into(), code)
        } else if let Some(item) = line.strip_prefix("- ") {
            let item = spans(&more(item, |l| l.starts_with("  ")));
            if let Some(Block::List(all)) = page.blocks.last_mut() {
                all.push(item);
                continue;
            }
            Block::List(vec![item])
        } else if let Some(row) = line.strip_prefix("| ") {
            let (a, b) = row.trim_end_matches('|').split_once('|').expect("two columns");
            let row = (spans(a.trim()), spans(b.trim()));
            if let Some(Block::Table(all)) = page.blocks.last_mut() {
                all.push(row);
                continue;
            }
            Block::Table(vec![row])
        } else if line.starts_with("|-") {
            // The row above is the head of the table, which GitHub wants to have. It can be below another
            // table.
            if let Some(Block::Table(all)) = page.blocks.last_mut() {
                all.pop();
                if all.is_empty() {
                    continue;
                }
            }
            Block::Table(Vec::new())
        } else {
            let text = spans(&more(line, |l| !l.is_empty() && !l.starts_with("```") && !l.starts_with("- ")));
            // How an entry is used can be the first thing below its name.
            if let (Some(Block::Entry(name, usage @ None)), [Span::Code(code)]) = (page.blocks.last_mut(), text.as_slice())
                && code.starts_with(name.as_str())
            {
                *usage = Some(code.clone());
                continue;
            }
            Block::Paragraph(text)
        };
        page.blocks.push(block);
    }
    page
}

// ---- For the browser ----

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

fn spans_html(text: &[Span]) -> String {
    let part = |s: &Span| match s {
        Span::Plain(t) => escape(t),
        Span::Code(t) => format!("<code>{}</code>", escape(t)),
        Span::Emphasis(t) => format!("<em>{}</em>", escape(t)),
        // Other pages of the manual are inside of the browser, too.
        Span::Link { text, to } => match linked(to) {
            Some(page) => format!("<a href=\"browser:manual/{}\">{}</a>", page.id(), escape(&page.title())),
            None => format!("<a href=\"{}\">{}</a>", escape(to), escape(text)),
        },
    };
    text.iter().map(part).collect()
}

/// Links to everything that can be looked up on a page, by section.
pub fn contents(page: &Page) -> String {
    let mut rows = String::new();
    let mut section = "";
    for b in &page.blocks {
        match b {
            Block::Section(t) => section = t,
            Block::Entry(name, _) => {
                if !section.is_empty() {
                    rows += &format!("<tr><td>{}<td>", escape(section));
                    section = "";
                }
                rows += &format!("<a href=\"#{0}\">{0}</a> ", escape(name));
            }
            _ => {}
        }
    }
    if rows.is_empty() { rows } else { format!("<table>{rows}</table>") }
}

pub fn html(blocks: &[Block]) -> String {
    let one = |b: &Block| match b {
        Block::Section(t) => format!("<h2 id=\"{0}\">{0}</h2>", escape(t)),
        Block::Subsection(t) => format!("<h3>{}</h3>", escape(t)),
        Block::Entry(name, usage) => format!("<h3 id=\"{}\"><code>{}</code></h3>", escape(name), escape(usage.as_ref().unwrap_or(name))),
        Block::Paragraph(t) => format!("<p>{}</p>", spans_html(t)),
        Block::List(all) => format!("<ul>{}</ul>", all.iter().map(|t| format!("<li>{}", spans_html(t))).collect::<String>()),
        Block::Table(all) => format!("<table>{}</table>", all.iter().map(|(a, b)| format!("<tr><td>{}<td>{}", spans_html(a), spans_html(b))).collect::<String>()),
        Block::Code(_, text) => format!("<pre>{}</pre>", escape(text)),
    };
    blocks.iter().map(one).collect()
}

// ---- For man ----

/// A text that is nothing but text for roff. In code, all characters have to be those that can be
/// copied and typed.
fn roff(text: &str, is_code: bool) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\\' => out += "\\e",
            '-' if is_code => out += "\\-",
            '\'' if is_code => out += "\\(aq",
            '`' => out += "\\(ga",
            '^' => out += "\\(ha",
            '~' => out += "\\(ti",
            '"' => out += "\\(dq",
            c if c.is_ascii() => out.push(c),
            c => out += &format!("\\[u{:04X}]", c as u32),
        }
    }
    out
}

fn spans_roff(text: &[Span]) -> String {
    let part = |s: &Span| match s {
        Span::Plain(t) => roff(t, false),
        Span::Code(t) => format!("\\fB{}\\fR", roff(t, true)),
        Span::Emphasis(t) => format!("\\fI{}\\fR", roff(t, false)),
        Span::Link { text, to } => match linked(to) {
            Some(page) => format!("\\fB{}\\fR({})", roff(&page.name(), true), page.section),
            None => format!("{} (\\fI{}\\fR)", roff(text, false), roff(to, true)),
        },
    };
    let text: String = text.iter().map(part).collect();
    text.lines().map(|l| line(l) + "\n").collect()
}

/// How far the explanation of an entry is to the right of its name.
const INDENT: u8 = 7;

/// Keeps a line from being read as a request.
fn line(text: &str) -> String {
    if text.starts_with(['.', '\'']) { format!("\\&{text}") } else { text.into() }
}

/// A page for `man`. `version` and `date` are for its last line.
pub fn man(page: &Page, version: &str, date: &str) -> String {
    let (name, upper) = (roff(&page.name(), true), page.name().to_uppercase());
    let mut out = format!(".TH {upper} {} \"{date}\" \"{PROGRAM} {version}\"\n.SH NAME\n{name} \\- {}\n", page.section, roff(&page.about, false));
    // Paragraphs below an entry are indented like it.
    let mut inside = false;
    let mut first = false;
    for (i, block) in page.blocks.iter().enumerate() {
        let mut is_first = std::mem::take(&mut first);
        // What is in front of all sections belongs into those that every manpage begins with.
        if let (0, Block::Code(..)) = (i, block) {
            out += ".SH SYNOPSIS\n";
            is_first = true;
        } else if i == 0 || (i == 1 && matches!(page.blocks[0], Block::Code(..))) {
            out += ".SH DESCRIPTION\n";
            is_first = true;
        }
        match block {
            Block::Section(t) => {
                out += &format!(".SH {}\n", roff(&t.to_uppercase(), false));
                (inside, first) = (false, true);
            }
            Block::Subsection(t) => {
                out += &format!(".SS {}\n", roff(t, false));
                (inside, first) = (false, true);
            }
            Block::Entry(name, usage) => {
                out += &format!(".TP {INDENT}\n\\fB{}\\fR\n", roff(usage.as_ref().unwrap_or(name), true));
                (inside, first) = (true, true);
            }
            Block::Paragraph(t) => {
                if !is_first {
                    out += &if inside { format!(".IP \"\" {INDENT}\n") } else { ".PP\n".into() };
                }
                out += &spans_roff(t);
            }
            Block::List(_) | Block::Table(_) => {
                if inside {
                    out += ".RS\n";
                }
                let rows: Vec<(String, String)> = match block {
                    Block::List(all) => all.iter().map(|t| (".IP \\(bu 2\n".into(), spans_roff(t))).collect(),
                    Block::Table(all) => {
                        let width = all.iter().map(|(a, _)| plain(a).chars().count() + 2).filter(|w| *w <= 26).max().unwrap_or(26);
                        all.iter().map(|(a, b)| (format!(".TP {width}\n{}", spans_roff(a)), spans_roff(b))).collect()
                    }
                    _ => unreachable!("matched above"),
                };
                for (i, (begin, text)) in rows.iter().enumerate() {
                    // No empty lines between them.
                    if i == 1 {
                        out += ".PD 0\n";
                    }
                    out += begin;
                    out += text;
                }
                if rows.len() > 1 {
                    out += ".PD\n";
                }
                if inside {
                    out += ".RE\n";
                }
            }
            Block::Code(_, text) => {
                out += if inside {
                    ".RS\n.IP \"\" 4\n.nf\n"
                } else if i == 0 {
                    ".RS 0\n.nf\n"
                } else if is_first {
                    ".RS 4\n.nf\n"
                } else {
                    ".PP\n.RS 4\n.nf\n"
                };
                for l in text.lines() {
                    out += &line(&roff(l, true));
                    out.push('\n');
                }
                out += ".fi\n.RE\n";
            }
        }
    }
    out
}

/// Year, month and day of a time in seconds since 1970.
pub fn date(time: u64) -> String {
    // Days since the 1st of March of the year 0, as leap days are at the end of a year then.
    let days = time / 86400 + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (d, m) = (day - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    format!("{}-{m:02}-{d:02}", era * 400 + year + u64::from(m < 3))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = "# x-y(5): an example\n\nOne *two* `a-b`\n.three [four](browser.1.md).\n\n## Words\n\n### `open`\n\n`open [-t] <x>`\n\nOpens \\*. And more.\n\n- one\n  more\n- two\n\n| Key | |\n|---|---|\n| `<a>` | b |\n\n| c | |\n|---|---|\n| d | e |\n| f | g |\n\n```conf\nset 'x'\n.y \\\n```\n";

    #[test]
    fn markdown() {
        let p = parse(EXAMPLE);
        assert_eq!((p.title(), p.file(), p.about.as_str()), ("x-y(5)".into(), "x-y.5".into(), "an example"));
        let e = p.entry("open").unwrap();
        assert_eq!((e.usage, e.summary(0), e.blocks.len()), ("open [-t] <x>", "Opens *".into(), 5));
        let Block::List(items) = &e.blocks[1] else { panic!() };
        assert_eq!(items.iter().map(|i| plain(i)).collect::<Vec<_>>(), ["one more", "two"]);
        assert!(matches!(&e.blocks[2], Block::Table(rows) if rows.len() == 1));
        assert!(matches!(&e.blocks[3], Block::Table(rows) if rows.len() == 2));
        assert_eq!(p.section("Words").len(), 6);
    }

    #[test]
    fn to_html() {
        let html = html(&parse(EXAMPLE).blocks);
        assert!(html.contains(&format!("<p>One <em>two</em> <code>a-b</code>\n.three <a href=\"browser:manual/browser\">{PROGRAM}(1)</a>.</p>")), "{html}");
        assert!(html.contains("<h3 id=\"open\"><code>open [-t] &lt;x&gt;</code></h3>") && html.contains("<pre>set &#39;x&#39;\n.y \\\n</pre>"));
    }

    #[test]
    fn to_roff() {
        let text = man(&parse(EXAMPLE), "1.2", "2026-02-03");
        assert!(text.contains(&format!(".TH X-Y 5 \"2026-02-03\" \"{PROGRAM} 1.2\"\n.SH NAME\nx\\-y \\- an example\n.SH DESCRIPTION\nOne ")), "{text}");
        assert!(text.contains(&format!("One \\fItwo\\fR \\fBa\\-b\\fR\n\\&.three \\fB{}\\fR(1).\n", roff(PROGRAM, true))));
        assert!(text.contains(".TP 7\n\\fBopen [\\-t] <x>\\fR\nOpens *. And more.\n.RS\n.IP \\(bu 2\none\nmore\n.PD 0\n.IP \\(bu 2\ntwo\n.PD\n.RE\n.RS\n.TP 5\n\\fB<a>\\fR\nb\n.RE\n"));
        assert!(text.ends_with(".RS\n.IP \"\" 4\n.nf\nset \\(aqx\\(aq\n\\&.y \\e\n.fi\n.RE\n"));
    }

    #[test]
    fn another_name() {
        for (text, renamed) in [
            ("browser ':open browser:help'", "x-y ':open browser:help'"),
            ("~/.config/browser/config browser", "~/.config/x-y/config x-y"),
            ("browser-bookmarks browser.desktop browser(5)", "x-y-bookmarks x-y.desktop x-y(5)"),
            ("default-web-browser browsers BROWSER_URL browser_x", "default-web-browser browsers BROWSER_URL browser_x"),
        ] {
            assert_eq!(with_name(text, "x-y"), renamed);
        }
    }

    #[test]
    fn menus() {
        let text = desktop_entry();
        for line in [format!("Name={TITLE}"), format!("Exec={PROGRAM} %U"), format!("Icon={PROGRAM}"), format!("StartupWMClass={PROGRAM}")] {
            assert!(text.lines().any(|l| l == line), "{line}");
        }
    }

    #[test]
    fn dates() {
        assert_eq!([0, 951_782_400, 951_868_800, 1_798_761_600].map(date), ["1970-01-01", "2000-02-29", "2000-03-01", "2027-01-01"]);
    }

    /// Mistakes that GitHub would show, or that lead nowhere.
    #[test]
    fn pages_are_clean() {
        fn check(page: &Page, text: &[Span]) {
            for s in text {
                match s {
                    Span::Plain(t) | Span::Emphasis(t) => assert!(!t.is_empty() && !t.contains(['<', '`', '*', '[', '|']), "{}: {t}", page.title()),
                    Span::Code(t) => assert!(!t.trim().is_empty(), "{}", page.title()),
                    Span::Link { text, to } => {
                        let other = linked(to);
                        assert!(other.is_some_and(|p| format!("{}({})", p.file, p.section) == *text) || to.starts_with("https://"), "{}: {to}", page.title());
                    }
                }
            }
        }
        for p in pages() {
            assert!(!p.about.ends_with('.') && p.about.len() < 70 && p.section(SEE).len() == 1, "{}", p.title());
            for b in &p.blocks {
                match b {
                    Block::Paragraph(t) => check(p, t),
                    Block::List(all) => all.iter().for_each(|t| check(p, t)),
                    Block::Table(all) => all.iter().for_each(|(a, b)| [a, b].iter().for_each(|t| check(p, t))),
                    // In a terminal with 80 characters. Only some bars have more.
                    Block::Code(_, t) => assert!(t.lines().all(|l| l.replace(PROGRAM, "browser").chars().count() <= 70 || l.starts_with("bar ")), "{}: {t}", p.title()),
                    _ => {}
                }
            }
            let mut names: Vec<&str> = p.entries().map(|e| e.name).collect();
            names.sort_unstable();
            assert!(names.windows(2).all(|w| w[0] != w[1]), "{}", p.title());
        }
        assert!(find("config").is_some_and(|p| p.section == 5) && find("browser").is_some_and(|p| p.section == 1) && find("settings").is_some());
    }

    const SEE: &str = "See also";
}
