//! Trusted sites: pages on which filtering is switched off. Same directives as uBlock Origin:
//! a plain host, a URL with optional `*`, or a `/regular expression/`.

use crate::host;
use regex::Regex;

#[derive(Debug, Clone)]
enum Matcher {
    Host(String),
    Exact(String),
    Pattern(Regex),
    /// A regular expression this engine cannot run (e.g. look-ahead). Kept, but never matches.
    Unsupported,
}

#[derive(Debug, Clone)]
pub struct Directive {
    pub text: String,
    matcher: Matcher,
}

impl Directive {
    /// Parses one directive. Comments and empty lines are errors here; callers skip them.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text.is_empty() || text.starts_with('#') {
            return Err("empty".into());
        }
        if text.len() > 2 && text.starts_with('/') && text.ends_with('/') {
            let matcher = Regex::new(&text[1..text.len() - 1]).map_or(Matcher::Unsupported, Matcher::Pattern);
            return Ok(Self { text: text.into(), matcher });
        }
        if !text.contains('/') {
            let host = host::normalize(text).ok_or_else(|| format!("invalid host \"{text}\""))?;
            return Ok(Self { text: host.clone(), matcher: Matcher::Host(host) });
        }
        if text.contains(char::is_whitespace) {
            return Err("a URL must not contain spaces".into());
        }
        let matcher = if text.contains('*') {
            let pattern = regex::escape(text).replace(r"\*", ".*?");
            Regex::new(&pattern).map_or(Matcher::Unsupported, Matcher::Pattern)
        } else {
            Matcher::Exact(text.into())
        };
        Ok(Self { text: text.into(), matcher })
    }

    pub fn is_supported(&self) -> bool {
        !matches!(self.matcher, Matcher::Unsupported)
    }

    pub fn matches(&self, url: &str, page_host: &str) -> bool {
        match &self.matcher {
            Matcher::Host(domain) => host::is_within(page_host, domain),
            Matcher::Exact(exact) => url == exact,
            Matcher::Pattern(regex) => regex.is_match(url),
            Matcher::Unsupported => false,
        }
    }
}

#[derive(Default, Debug, Clone)]
pub struct TrustedSites(pub Vec<Directive>);

impl TrustedSites {
    /// The first directive matching a page, if any.
    pub fn find(&self, page_url: &str) -> Option<&Directive> {
        if self.0.is_empty() {
            return None;
        }
        let url = page_url.split('#').next().unwrap_or(page_url);
        let host = host::of_url(url).unwrap_or("");
        self.0.iter().find(|d| d.matches(url, host))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trusted(directive: &str, url: &str) -> bool {
        TrustedSites(vec![Directive::parse(directive).unwrap()]).find(url).is_some()
    }

    #[test]
    fn directives() {
        assert!(trusted("example.com", "https://www.example.com/x#y"));
        assert!(!trusted("example.com", "https://notexample.com/"));
        assert!(trusted("https://example.com/a", "https://example.com/a#frag"));
        assert!(!trusted("https://example.com/a", "https://example.com/ab"));
        assert!(trusted("example.com/news/*", "https://example.com/news/1"));
        assert!(!trusted("example.com/news/*", "https://example.com/sport/1"));
        assert!(trusted(r"/^https?:\/\/[a-z]+\.example\.com\//", "http://abc.example.com/"));
        let lookahead = Directive::parse("/(?=x)y/").unwrap();
        assert!(!lookahead.is_supported());
        assert!(Directive::parse("# comment").is_err());
        assert!(Directive::parse("a b").is_err());
    }
}
