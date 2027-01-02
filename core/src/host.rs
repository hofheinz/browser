//! Host names: normalisation, the suffix walk used by all rule lookups, and first/third party.

/// Normalises a host as it appears in a rule or URL: lower case, punycode, no trailing dot.
/// Returns `None` if the result contains characters that cannot occur in a host.
pub fn normalize(host: &str) -> Option<String> {
    let host = host.trim().trim_end_matches('.');
    if host.is_empty() {
        return None;
    }
    let ascii = if host.is_ascii() {
        host.to_ascii_lowercase()
    } else {
        idna::domain_to_ascii(host).ok()?
    };
    is_plausible(&ascii).then_some(ascii)
}

/// The same character set uBlock Origin accepts in rule host names.
fn is_plausible(host: &str) -> bool {
    !host.is_empty()
        && host
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'z' | b'_' | b'.' | b'[' | b']' | b':' | b'%' | b'-'))
}

/// `true` for IPv4 addresses and bracketed or bare IPv6 addresses.
pub fn is_ip(host: &str) -> bool {
    host.starts_with('[') || host.contains(':') || host.parse::<std::net::Ipv4Addr>().is_ok()
}

/// Iterates over the scopes that apply to `host`, most specific first, ending with `*`:
/// `a.example.com`, `example.com`, `com`, `*`. IP addresses are not split.
pub fn scopes(host: &str) -> Scopes<'_> {
    Scopes { rest: Some(host), ip: is_ip(host) }
}

pub struct Scopes<'a> {
    rest: Option<&'a str>,
    ip: bool,
}

impl<'a> Iterator for Scopes<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        let current = self.rest?;
        self.rest = if current == "*" {
            None
        } else if self.ip || current.is_empty() {
            Some("*")
        } else {
            match current.find('.') {
                Some(dot) => Some(&current[dot + 1..]),
                None => Some("*"),
            }
        };
        Some(current)
    }
}

/// The registrable domain ("example.co.uk"), or the host itself where there is none.
pub fn site(host: &str) -> &str {
    if is_ip(host) {
        return host;
    }
    match addr::parse_domain_name(host) {
        Ok(name) => match name.root() {
            // `root()` borrows from `host`, but only through `name`; recover the slice.
            Some(root) => &host[host.len() - root.len()..],
            None => host,
        },
        Err(_) => host,
    }
}

/// `true` if `host` is `domain` or one of its subdomains.
pub fn is_within(host: &str, domain: &str) -> bool {
    host == domain
        || (host.len() > domain.len()
            && host.ends_with(domain)
            && host.as_bytes()[host.len() - domain.len() - 1] == b'.')
}

/// uBlock Origin's definition: `destination` lies outside the registrable domain of `source`.
pub fn is_third_party(source: &str, destination: &str) -> bool {
    if source.is_empty() || source == "*" || destination == "*" {
        return false;
    }
    !is_within(destination, site(source))
}

/// Host of an absolute URL, without port, user info or validation of the rest. For `blob:` URLs, the
/// host of the page that made them. Without the dot some hosts end with, as it leads to the same
/// server.
pub fn of_url(url: &str) -> Option<&str> {
    let host = raw(url)?.trim_end_matches('.');
    (!host.is_empty()).then_some(host)
}

/// `https://example.com./` as `https://example.com/`. For browsers these are two sites, with
/// cookies and storage of their own, which could be used to get around the settings of the first.
pub fn without_dot(url: &str) -> Option<String> {
    let host = raw(url)?;
    let start = host.as_ptr() as usize - url.as_ptr() as usize;
    let trimmed = host.trim_end_matches('.');
    (trimmed.len() < host.len()).then(|| format!("{}{trimmed}{}", &url[..start], &url[start + host.len()..]))
}

fn raw(url: &str) -> Option<&str> {
    let after = &url[url.find("://")? + 3..];
    let end = after.find(['/', '?', '#', '\\']).unwrap_or(after.len());
    let authority = &after[..end];
    let authority = &authority[authority.rfind('@').map_or(0, |i| i + 1)..];
    let host = if authority.starts_with('[') {
        &authority[..authority.find(']')? + 1]
    } else {
        &authority[..authority.find(':').unwrap_or(authority.len())]
    };
    (!host.is_empty()).then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes() {
        assert_eq!(normalize("WWW.Example.COM."), Some("www.example.com".into()));
        assert_eq!(normalize("müller.example"), Some("xn--mller-kva.example".into()));
        assert_eq!(normalize("[::1]"), Some("[::1]".into()));
        assert_eq!(normalize(""), None);
        assert_eq!(normalize("a b"), None);
        assert_eq!(normalize("a/b"), None);
        assert_eq!(normalize("*"), None);
    }

    #[test]
    fn hosts_of_urls() {
        assert_eq!(of_url("https://u:p@a.example.:8080/x"), Some("a.example"));
        assert_eq!(of_url("blob:https://a.example/1-2"), Some("a.example"));
        assert_eq!((of_url("about:blank#//bank.example"), of_url("https://./")), (None, None));
        assert_eq!(without_dot("https://u:p@a.example.:8080/x.").as_deref(), Some("https://u:p@a.example:8080/x."));
        assert_eq!((without_dot("https://a.example/x."), without_dot("https://[::1]/")), (None, None));
    }

    #[test]
    fn walks_scopes() {
        let v: Vec<_> = scopes("a.b.example.com").collect();
        assert_eq!(v, ["a.b.example.com", "b.example.com", "example.com", "com", "*"]);
        assert_eq!(scopes("192.168.1.1").collect::<Vec<_>>(), ["192.168.1.1", "*"]);
        assert_eq!(scopes("[::1]").collect::<Vec<_>>(), ["[::1]", "*"]);
        assert_eq!(scopes("localhost").collect::<Vec<_>>(), ["localhost", "*"]);
        assert_eq!(scopes("*").collect::<Vec<_>>(), ["*"]);
        assert_eq!(scopes("").collect::<Vec<_>>(), ["", "*"]);
    }

    #[test]
    fn finds_site() {
        assert_eq!(site("a.b.example.com"), "example.com");
        assert_eq!(site("example.co.uk"), "example.co.uk");
        assert_eq!(site("x.example.co.uk"), "example.co.uk");
        assert_eq!(site("co.uk"), "co.uk");
        assert_eq!(site("user.github.io"), "user.github.io");
        assert_eq!(site("localhost"), "localhost");
        assert_eq!(site("10.0.0.1"), "10.0.0.1");
    }

    #[test]
    fn party() {
        assert!(!is_third_party("www.example.com", "cdn.example.com"));
        assert!(!is_third_party("www.example.com", "example.com"));
        assert!(is_third_party("www.example.com", "notexample.com"));
        assert!(is_third_party("a.github.io", "b.github.io"));
        assert!(!is_third_party("*", "example.com"));
        assert!(!is_third_party("localhost", "localhost"));
        assert!(is_third_party("10.0.0.1", "10.0.0.2"));
    }

    #[test]
    fn url_hosts() {
        assert_eq!(of_url("https://example.com/x"), Some("example.com"));
        assert_eq!(of_url("https://user:pw@example.com:8443?x"), Some("example.com"));
        assert_eq!(of_url("https://good.example@evil.example/"), Some("evil.example"));
        assert_eq!(of_url("https://evil.example\\@good.example/"), Some("evil.example"));
        assert_eq!(of_url("http://[::1]:80/"), Some("[::1]"));
        assert_eq!(of_url("about:blank"), None);
        assert_eq!(of_url("https:///x"), None);
    }
}
