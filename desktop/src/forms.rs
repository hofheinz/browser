//! What entries of the password manager look like: the formats that the user can choose for them, and
//! which pages they are for.

use crate::{bars, guard, language};
use browser_core::host;

/// What is known about an address. In formats, and for the two programs.
pub const ADDRESS: [&str; 6] = ["url", "origin", "scheme", "host", "path", "site"];
/// The same for the name of an entry. This is the name of a file in many password managers, so there is
/// nothing in it that could lead to another directory.
pub const EID: [&str; 5] = ["random", "time", "scheme", "host", "site"];
/// Keys of entries that are never fields.
pub const OTHERS: [&str; 4] = ["eid", "type", "url", "info"];

/// Names that are understood in every entry, beside those of the settings: an `id` was possible without
/// `#` before, and without a name, what is in front of the type can be missing.
const USUAL: &str = "field.{id}:{type} field.{id} :{type}";

pub fn part(url: &str, name: &str) -> Option<String> {
    Some(match name {
        "url" => url.into(),
        "origin" => guard::origin(url).unwrap_or_default(),
        "scheme" => bars::parts(url).0.trim_end_matches("://").into(),
        "host" => host::of_url(url).unwrap_or("").into(),
        "path" => bars::parts(url).2.into(),
        "site" => guard::site(url),
        _ => return None,
    })
}

/// The single formats in a setting. In quotes, they can contain spaces.
pub fn formats(setting: &str) -> Vec<String> {
    language::words(setting).unwrap_or_default().iter().map(|w| w.expand(&|_| None)).collect()
}

/// Formats for the names of fields in entries that were stored with another setting, or by hand.
pub fn readable(setting: &str, default: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for f in [setting, default, USUAL].into_iter().flat_map(formats) {
        if !all.contains(&f) {
            all.push(f);
        }
    }
    all
}

/// Why a format cannot be used, if there is a list of what it can contain.
pub fn check(format: &str, known: Option<&[&str]>) -> Result<(), String> {
    let (names, texts) = language::split_values(format);
    if texts.iter().any(|t| t.contains(['{', '}'])) {
        return Err(format!("there is a brace too many in \"{format}\", or something in braces that is no value"));
    }
    if let Some(known) = known {
        let list = || known.iter().map(|k| format!("{{{k}}}")).collect::<Vec<_>>().join(", ");
        if let Some((wrong, _)) = names.iter().find(|(n, _)| !known.contains(n)) {
            return Err(format!("{{{wrong}}} is not possible here, only {}", list()));
        }
    }
    if names.is_empty() {
        return Err(format!("\"{format}\" has to contain a value in braces"));
    }
    Ok(())
}

/// Whether a key can be the name of a field. An entry can also contain secrets that are not for the page.
pub fn is_field(key: &str, formats: &[String]) -> bool {
    let is_number = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let without_number = key.rsplit_once('#').filter(|(_, n)| is_number(n)).map(|(k, _)| k);
    !OTHERS.contains(&key) && formats.iter().any(|f| could_be(key, f) || without_number.is_some_and(|k| could_be(k, f)))
}

/// Whether there are values for this format that make this text of it. None of them is empty.
fn could_be(text: &str, format: &str) -> bool {
    let (_, texts) = language::split_values(format);
    let after_one = |t: &str| t.char_indices().nth(1).map_or(t.len(), |(i, _)| i);
    let Some((last, others)) = texts.split_last() else { return false };
    let Some((first, middle)) = others.split_first() else { return text == *last };
    let Some(mut rest) = text.strip_prefix(first) else { return false };
    for t in middle {
        let from = after_one(rest);
        let Some(at) = rest[from..].find(t).filter(|_| !rest.is_empty()) else { return false };
        rest = &rest[from + at + t.len()..];
    }
    !rest.is_empty() && rest[after_one(rest)..].ends_with(last)
}

/// Whether an entry with this address can be filled in on a page without a question. Without a scheme, it
/// counts as encrypted, so that it is not given to everybody who can change the connection.
pub fn is_for(entry: &str, origin: &str, check: &str) -> bool {
    let entry = if entry.contains("://") { entry.to_string() } else { format!("https://{entry}") };
    let Some(of) = guard::origin(&entry) else { return false };
    let Some(name) = host::of_url(&of) else { return false };
    let (was_open, is_open) = (of.starts_with("http://"), origin.starts_with("http://"));
    of == origin
        // What was stored without encryption may be used with it, but not the other way round.
        || was_open && guard::encrypted(&of) == format!("{origin}/")
        || check == "host" && host::of_url(origin) == Some(name) && (was_open || !is_open)
        || check == "site" && !is_open && guard::site(&of) == guard::site(origin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_of_addresses() {
        let all = |url: &str| ADDRESS.map(|n| part(url, n).unwrap());
        let url = "https://login.a.example.org:8443/x/y?z#1";
        assert_eq!(all(url), [url, "https://login.a.example.org:8443", "https", "login.a.example.org", "/x/y?z#1", "example.org"]);
        assert_eq!(all("http://192.0.2.1/"), ["http://192.0.2.1/", "http://192.0.2.1", "http", "192.0.2.1", "", "192.0.2.1"]);
        assert_eq!(part(url, "random"), None);
    }

    #[test]
    fn checks() {
        assert_eq!(check("{scheme}://{host}", Some(&ADDRESS)), Ok(()));
        assert!(check("{scheme}://{hots}", Some(&ADDRESS)).unwrap_err().contains("{hots} is not possible here, only {url}, {origin}"));
        assert!(check("form.{path}", Some(&EID)).is_err() && check("form.{url}", Some(&EID)).is_err());
        assert!(check("{data-test} {aria-label}", None).is_ok());
        for wrong in ["", "name", "{Name}", "{name", "name}", "{}", "{{name}}"] {
            assert!(check(wrong, None).is_err(), "{wrong}");
        }
    }

    #[test]
    fn names_of_fields() {
        let default = crate::settings::find("form.fields").unwrap().default;
        let usual = readable(default, default);
        assert_eq!(usual.len(), 8);
        for yes in ["field.user:text", "field.user", "field.:password", ":password", "field.#pw:password#2", "field.a:b", "field.#"] {
            assert!(is_field(yes, &usual), "{yes}");
        }
        for no in ["url", "type", "eid", "info", "note", "field.", ":", "", "totp", "my field.user"] {
            assert!(!is_field(no, &usual), "{no}");
        }
        let own = readable("login/{type}/{autocomplete} '{name} x'", default);
        for yes in ["login/text/username", "login/password/a/b", "a x", "a x x", "ä x#12", "field.old:text"] {
            assert!(is_field(yes, &own), "{yes}");
        }
        for no in ["login/text/", "login//username", "login/x", " x", "x", "a x#", "a x#y"] {
            assert!(!is_field(no, &own), "{no}");
        }
        // With a format like this, everything else can be a field.
        assert!(is_field("note", &readable("{name}", default)) && !is_field("url", &readable("{name}", default)));
    }

    #[test]
    fn pages_of_entries() {
        let same = |entry, page, check| is_for(entry, &guard::origin(page).unwrap(), check);
        for check in ["origin", "host", "site"] {
            assert!(same("https://a.example", "https://a.example/x", check));
            assert!(same("https://a.example:443/login", "https://a.example", check));
            assert!(same("http://a.example", "https://a.example", check));
            assert!(same("http://a.example", "http://a.example", check));
            assert!(same("a.example", "https://a.example", check) && same("a.example/login", "https://a.example", check));
            // Never with less protection than before, and that is not known here.
            assert!(!same("https://a.example", "http://a.example", check) && !same("a.example", "http://a.example", check));
            for other in ["", "https://", "a", "https://b.example", "https://a.example@b.example", "https://a.example.b.example", "file:///a.example", "a.example:8080@b.example"] {
                assert!(!same(other, "https://a.example", check), "{other}");
            }
            assert_eq!(same("https://a.example", "https://a.example:8443", check), check != "origin");
            assert_eq!(same("https://www.a.example", "https://login.a.example", check), check == "site");
            assert_eq!(same("a.example", "https://login.a.example", check), check == "site");
            assert_eq!(same("http://a.example", "http://a.example:8080", check), check == "host");
            assert!(!same("http://www.a.example", "http://login.a.example", check));
        }
    }
}
