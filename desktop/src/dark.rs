//! Dark pages by means of a style sheet: one of two that are built in, and one of the user.

use crate::settings::Settings;
use browser_core::host;
use serde_json::{Value, json};

pub const FLAT: &str = include_str!("dark/flat.css");
pub const INVERT: &str = include_str!("dark/invert.css");

/// The style as it is set up now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dark {
    own: String,
    built_in: String,
    only_bright: bool,
}

impl Dark {
    /// `own` is what the user has written.
    pub fn new(settings: &Settings, own: &str) -> Self {
        let built_in = match settings.get("dark.style") {
            "flat" => FLAT,
            "invert" => INVERT,
            _ => "",
        };
        Self { own: with_values(own, settings), built_in: with_values(built_in, settings), only_bright: settings.is("dark.only-bright") }
    }

    /// What a script of ours needs to know in a document of this address.
    pub fn of(&self, url: &str) -> Value {
        // Not for printing. Within a layer, `!important` is stronger than that of the page, and most of
        // all in the first one.
        let own = for_host(&self.own, host::of_url(url).unwrap_or(""));
        json!({"css": format!("@media screen{{@layer{{{own}}}@layer{{{}}}}}", self.built_in), "onlyBright": self.only_bright})
    }
}

/// What a new file of the user begins with.
pub fn template(style: &str) -> String {
    let about = "/* Rules for dark pages, in addition to those of dark.style. The browser notices changes at once.\n   \
        !important makes them stronger than all others, and var(--dark-background), var(--dark-raised),\n   \
        var(--dark-foreground), var(--dark-border), var(--dark-link), var(--dark-visited) stand for the\n   \
        settings with these names. Rules for some sites:\n\n   \
        @site example.org, example.net {\n     .logo { filter: invert(1) !important; }\n   }\n*/\n";
    // Without a style, there is nothing yet that could be changed.
    if style == "none" { format!("{about}\n{FLAT}") } else { about.into() }
}

/// Puts the settings in place of variables. So pages do not get to see those.
pub fn with_values(css: &str, settings: &Settings) -> String {
    let mut css = css.to_string();
    for name in settings.names() {
        if let Some(short) = name.strip_prefix("dark.") {
            let unit = if matches!(short, "images" | "backgrounds") { "%" } else { "" };
            css = css.replace(&format!("var(--dark-{short})"), &format!("{}{unit}", settings.get(&name)));
        }
    }
    // Costs time for nothing.
    css.replace("filter: brightness(100%)", "filter: none").replace(" brightness(100%)", "")
}

/// Where the part of a style sheet ends that begins here and is not to be looked into: a comment or
/// a text in quotes.
fn opaque(css: &str, at: usize) -> Option<usize> {
    let rest = &css[at..];
    if let Some(comment) = rest.strip_prefix("/*") {
        return Some(comment.find("*/").map_or(css.len(), |i| at + i + 4));
    }
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let mut escaped = false;
    for (i, c) in rest.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            c if c == quote => return Some(at + i + 1),
            _ => {}
        }
    }
    Some(css.len())
}

/// Resolves `@site example.org, example.net { … }`: what is inside stays for these sites, including
/// all hosts that belong to them, and goes for all others.
pub fn for_host(css: &str, host: &str) -> String {
    let mut result = String::new();
    let mut at = 0;
    while at < css.len() {
        if let Some(end) = opaque(css, at) {
            result += &css[at..end];
            at = end;
            continue;
        }
        let rest = &css[at..];
        let Some((names, inside)) = rest.strip_prefix("@site").and_then(|r| r.split_once('{')) else {
            let c = rest.chars().next().unwrap_or_default();
            result.push(c);
            at += c.len_utf8();
            continue;
        };
        let start = css.len() - inside.len();
        let (mut depth, mut end) = (1, start);
        while end < css.len() && depth > 0 {
            if let Some(after) = opaque(css, end) {
                end = after;
                continue;
            }
            let c = css[end..].chars().next().unwrap_or_default();
            depth += i32::from(c == '{') - i32::from(c == '}');
            end += c.len_utf8();
        }
        let is_here = |name: &str| !name.is_empty() && (host == name || host.strip_suffix(name).is_some_and(|h| h.ends_with('.')));
        if names.split(',').any(|n| is_here(&n.trim().to_ascii_lowercase())) {
            result += if depth == 0 { &css[start..end - 1] } else { &css[start..] };
        }
        at = end;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_for_sites() {
        let css = "a{color:red}/* @site x { */\n@site example.org, Other.net { b{c:\"}\"} @media print { d{} } }\ne::before{content:'@site y {'}";
        let (before, after) = ("a{color:red}/* @site x { */\n", "\ne::before{content:'@site y {'}");
        assert_eq!(for_host(css, "www.example.org"), format!("{before} b{{c:\"}}\"}} @media print {{ d{{}} }} {after}"));
        assert_eq!(for_host(css, "other.net"), for_host(css, "example.org"));
        for host in ["notexample.org", "example.net", "org", ""] {
            assert_eq!(for_host(css, host), format!("{before}{after}"), "{host}");
        }
        for (url, is_here) in [("http://192.168.1.1/login", true), ("https://192.168.1.1:8443/", true), ("http://192.168.1.10/", false), ("http://[::1]:80/", true)] {
            assert_eq!(for_host("@site 192.168.1.1, [::1] {a{}}", host::of_url(url).unwrap()) == "a{}", is_here, "{url}");
        }
        // Unfinished, as while somebody is writing it.
        assert_eq!(for_host("x{}@site a.org { ü{", "a.org"), "x{} ü{");
        assert_eq!(for_host("x{}@site a.org { ü{", "b.org"), "x{}");
        for css in ["@site", "@site a.org", "/*", "'", "\"\\", "@site a.org{'"] {
            for_host(css, "a.org");
        }
    }

    #[test]
    fn values() {
        let mut s = Settings::default();
        s.set("dark.background", "#123456").unwrap();
        s.set("dark.keep", ".x, pre").unwrap();
        for style in ["flat", "invert"] {
            s.set("dark.style", style).unwrap();
            s.set("dark.images", "80").unwrap();
            let dark = Dark::new(&s, "p { color: var(--dark-background); } @site a.org { i { top: 0 } }");
            let of = |url: &str| dark.of(url)["css"].as_str().unwrap().to_string();
            let css = of("https://a.org/");
            assert!(css.contains("p { color: #123456; }") && css.contains("brightness(80%)") && css.contains(":is(.x, pre)") && !css.contains("var(--dark"), "{css}");
            assert!(of("https://www.a.org/x").contains("i { top: 0 }") && !of("https://b.org/").contains("i { top: 0 }"));
            s.set("dark.images", "100").unwrap();
            assert!(!Dark::new(&s, "").built_in.contains("brightness"));
        }
        s.set("dark.style", "none").unwrap();
        assert!(template("none").contains(FLAT) && !template("flat").contains(FLAT));
        // The explanation of sites is none of them.
        let about = template("flat");
        assert_eq!((for_host(&about, "example.org"), for_host(&about, "a.org")), (about.clone(), about));
        assert_eq!(Dark::new(&s, "x{}"), Dark { own: "x{}".into(), built_in: String::new(), only_bright: true });
    }
}
