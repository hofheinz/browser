//! The filter lists, compiled. Wraps the `adblock` crate.

use adblock::lists::{FilterFormat, FilterSet, ParseOptions, RuleTypes};
use adblock::request::Request;
use adblock::resources::{InMemoryResourceStorage, PermissionMask, Resource};
use adblock::Engine;
use adblock::sourcemap::FilterRuleDebugInfo;
use crate::rules::RequestType;
use base64::{Engine as _, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeSet;

/// uBlock Origin's scriptlets and redirect resources, see `tools/dev/gen_resources.mjs`.
const RESOURCES: &str = include_str!("../resources/ubo.json");

/// Permission needed by scriptlets that uBO marks with `requiresTrust`.
const TRUSTED: PermissionMask = PermissionMask::from_bits(1);

pub struct Source<'a> {
    pub id: &'a str,
    pub title: &'a str,
    /// Text after [`crate::lists::expand`].
    pub text: &'a str,
    pub trusted: bool,
}

/// Name of the list a filter came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct SourceName {
    id: String,
    title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FilterMatch {
    pub filter: String,
    /// Title of the list.
    pub list: String,
}

/// Replacement for a blocked resource.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacement {
    pub mime: String,
    pub body: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Verdict {
    pub block: bool,
    /// The filter that decided: the blocking one, or the exception.
    pub filter: Option<FilterMatch>,
    pub replacement: Option<Replacement>,
    /// The URL without tracking parameters, if a `removeparam` filter applies.
    pub rewritten: Option<String>,
}

/// What to do inside a page.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PageFilters {
    /// Selectors of elements to hide.
    pub hide: Vec<String>,
    /// Procedural filters, as JSON objects.
    pub procedural: Vec<serde_json::Value>,
    /// Selectors excepted from generic filters.
    pub exceptions: Vec<String>,
    /// Generic filters are switched off here (`generichide`).
    pub no_generic: bool,
    /// Scriptlets, complete and ready to run in the page.
    pub script: String,
}

/// Our own part of the compiled filters.
#[derive(Default, Serialize, Deserialize)]
struct Extra {
    sources: Vec<SourceName>,
    /// Selectors of `#@#...` filters without a host, which the engine does not support.
    generic_exceptions: BTreeSet<String>,
}

pub struct Filters {
    engine: Engine,
    extra: Extra,
}

const MAGIC: &[u8; 8] = b"filters1";

impl Filters {
    pub fn compile(lists: &[Source]) -> Self {
        // "true" keeps the text of the filters, for the request log.
        let mut set = FilterSet::new(true);
        let mut extra = Extra::default();
        for list in lists {
            let format = if is_hosts_file(list.text) { FilterFormat::Hosts } else { FilterFormat::Standard };
            if matches!(format, FilterFormat::Standard) {
                extra.generic_exceptions.extend(list.text.lines().filter_map(generic_exception));
            }
            set.add_filter_list(
                adapt(list.text),
                ParseOptions {
                    format,
                    rule_types: RuleTypes::All,
                    permissions: if list.trusted { TRUSTED } else { PermissionMask::default() },
                },
            );
            extra.sources.push(SourceName { id: list.id.into(), title: list.title.into() });
        }
        Self::with_resources(Engine::new_with_filter_set(set), extra)
    }

    fn with_resources(mut engine: Engine, extra: Extra) -> Self {
        let resources: Vec<Resource> = serde_json::from_str(RESOURCES).expect("built-in resources");
        engine.use_resource_storage(InMemoryResourceStorage::from_resources(resources));
        Self { engine, extra }
    }

    /// For the on-device cache. Only readable by the same version of the core.
    pub fn serialize(&self) -> Vec<u8> {
        let extra = serde_json::to_vec(&self.extra).unwrap_or_default();
        let mut out = MAGIC.to_vec();
        out.extend((extra.len() as u32).to_le_bytes());
        out.extend(extra);
        out.extend(self.engine.serialize());
        out
    }

    pub fn deserialize(data: &[u8]) -> Option<Self> {
        let rest = data.strip_prefix(MAGIC)?;
        let (length, rest) = rest.split_first_chunk::<4>()?;
        let (extra, engine_data) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        let extra = serde_json::from_slice(extra).ok()?;
        let mut engine = Engine::default();
        engine.deserialize(engine_data).ok()?;
        Some(Self::with_resources(engine, extra))
    }

    fn describe(&self, info: FilterRuleDebugInfo) -> FilterMatch {
        let source = info.source_location.and_then(|l| self.extra.sources.get(l.source_index as usize));
        FilterMatch {
            filter: info.raw_line.unwrap_or_default(),
            list: source.map_or(String::new(), |s| s.title.clone()),
        }
    }

    /// Asks the lists about a request. `document` is the URL of the frame that makes the request.
    ///
    /// `kinds` are the types the request can have, most likely first. WebView does not tell the
    /// type, so there can be more than one. An exception for one of them wins, as wrongly blocked
    /// requests break pages.
    pub fn check(&self, document: &str, url: &str, kinds: &[RequestType], method: &str) -> Verdict {
        let mut blocked: Option<Verdict> = None;
        let mut excepted: Option<Verdict> = None;
        let mut rewritten = None;
        for kind in kinds {
            // A page counts as first party to itself.
            let document = if *kind == RequestType::Document { url } else { document };
            let Ok(request) = Request::new(url, document, adblock_type(*kind), method) else { continue };
            let r = self.engine.check_network_request(&request);
            let block = r.should_block();
            rewritten = rewritten.or(r.rewritten_url);
            if block && blocked.is_none() {
                blocked = Some(Verdict {
                    block: true,
                    filter: r.filter.map(|f| self.describe(f)),
                    replacement: r.redirect.as_deref().and_then(decode_data_url),
                    rewritten: None,
                });
                if r.important {
                    return blocked.unwrap_or_default();
                }
            } else if !block && r.exception.is_some() && excepted.is_none() {
                excepted = Some(Verdict { filter: r.exception.map(|f| self.describe(f)), ..Verdict::default() });
            }
        }
        excepted.or(blocked).unwrap_or(Verdict { rewritten, ..Verdict::default() })
    }

    /// Content security policies that `$csp` filters add to a document. Each is a separate policy.
    pub fn csp(&self, url: &str) -> Vec<String> {
        Request::new(url, url, "document", "get")
            .ok()
            .and_then(|r| self.engine.get_csp_directives(&r))
            .map(|all| all.split(',').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect())
            .unwrap_or_default()
    }

    pub fn page(&self, url: &str) -> PageFilters {
        let r = self.engine.url_cosmetic_resources(url);
        let sorted = |set: std::collections::HashSet<String>| {
            let mut v: Vec<String> = set.into_iter().collect();
            v.sort();
            v
        };
        let mut hide = sorted(r.hide_selectors);
        hide.retain(|s| !self.extra.generic_exceptions.contains(s));
        PageFilters {
            hide,
            procedural: sorted(r.procedural_actions).iter().filter_map(|j| serde_json::from_str(j).ok()).collect(),
            exceptions: sorted(r.exceptions),
            no_generic: r.generichide,
            script: r.injected_script,
        }
    }

    /// Generic filters for classes and IDs that occur in a page.
    pub fn generic(&self, classes: &[String], ids: &[String], exceptions: &[String]) -> Vec<String> {
        let exceptions = exceptions.iter().cloned().collect();
        let mut selectors = self.engine.hidden_class_id_selectors(classes, ids, &exceptions);
        selectors.retain(|s| !self.extra.generic_exceptions.contains(s));
        selectors
    }
}

/// The selector, if the line is a cosmetic exception for all sites.
fn generic_exception(line: &str) -> Option<String> {
    let selector = line.trim().strip_prefix("#@#")?;
    (!selector.starts_with("+js")).then(|| selector.trim().to_string())
}

/// Rewrites filters that uBO accepts and the engine does not, where there is an equivalent.
fn adapt(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        out.push_str(&adapt_line(line));
        out.push('\n');
    }
    out
}

fn adapt_line(line: &str) -> Cow<'_, str> {
    // "$document,csp=..." means the same as "$csp=...".
    if line.contains("csp") && !line.starts_with('!') && !line.contains("##") && !line.contains("#@#") {
        for (with, without) in [("$document,csp", "$csp"), ("$doc,csp", "$csp")] {
            if line.contains(with) {
                return Cow::Owned(line.replacen(with, without, 1));
            }
        }
    }
    Cow::Borrowed(line)
}

/// `127.0.0.1 host`, `0.0.0.0 host` or bare host names, one per line.
fn is_hosts_file(text: &str) -> bool {
    let mut hosts = 0;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).take(50) {
        let mut words = line.split_whitespace();
        if matches!(words.next(), Some("127.0.0.1" | "0.0.0.0" | "::1" | "::" | "255.255.255.255" | "fe80::1%lo0" | "ff00::0" | "ff02::1" | "ff02::2")) {
            hosts += 1;
        } else {
            return false;
        }
    }
    hosts > 0
}

fn adblock_type(kind: RequestType) -> &'static str {
    match kind {
        RequestType::InlineScript => "other",
        other => other.as_str(),
    }
}

fn decode_data_url(url: &str) -> Option<Replacement> {
    let (mime, body) = url.strip_prefix("data:")?.split_once(";base64,")?;
    let mime = if mime == "application/javascript" { "text/javascript" } else { mime };
    Some(Replacement { mime: mime.into(), body: BASE64_STANDARD.decode(body).ok()? })
}

#[cfg(test)]
mod tests {
    use super::*;
    use RequestType::*;

    fn filters(text: &str) -> Filters {
        Filters::compile(&[
            Source { id: "a", title: "List A", text, trusted: false },
            Source { id: "b", title: "List B", text: "||from-b.example^\nset.example##+js(trusted-set-cookie, a, b)", trusted: false },
        ])
    }

    const PAGE: &str = "https://page.example/x";

    #[test]
    fn blocks_and_names_the_filter() {
        let f = filters("||ads.example^\n@@||ads.example/ok^\n||img.example^$image\n||first.example^$third-party");
        let v = f.check(PAGE, "https://ads.example/x.js", &[Script], "get");
        assert!(v.block);
        assert_eq!(v.filter, Some(FilterMatch { filter: "||ads.example^".into(), list: "List A".into() }));
        let v = f.check(PAGE, "https://ads.example/ok/x.js", &[Script], "get");
        assert!(!v.block);
        assert_eq!(v.filter.unwrap().filter, "@@||ads.example/ok^");
        assert_eq!(f.check(PAGE, "https://from-b.example/", &[Image], "get").filter.unwrap().list, "List B");
        assert!(!f.check(PAGE, "https://img.example/x", &[Script], "get").block);
        assert!(!f.check("https://first.example/", "https://www.first.example/x", &[Script], "get").block);
        assert_eq!(f.check(PAGE, "https://nothing.example/", &[Script], "get"), Verdict::default());
    }

    #[test]
    fn uncertain_types() {
        let f = filters("||a.example^$script\n||b.example^\n@@||b.example^$xhr\n||c.example^$image");
        let check = |url: &str, kinds: &[RequestType]| f.check(PAGE, url, kinds, "get").block;
        assert!(check("https://a.example/", &[Xhr, Script]));
        assert!(check("https://b.example/", &[Script]));
        assert!(!check("https://b.example/", &[Script, Xhr]));
        assert!(!check("https://c.example/", &[Script, Xhr]));
    }

    #[test]
    fn documents() {
        // Like uBO's strict blocking: a filter for a whole host also blocks its pages.
        let f = filters("||host.example^\n||doc.example/x$document\n||all.example/x$all\n||path.example/x\n||third.example^$third-party");
        let check = |url: &str| f.check("", url, &[Document], "get").block;
        assert!(check("https://www.host.example/y"));
        assert!(check("https://doc.example/x"));
        assert!(check("https://all.example/x"));
        assert!(!check("https://path.example/x"));
        assert!(!check("https://third.example/"));
    }

    #[test]
    fn redirects() {
        let f = filters("||ads.example/a.js$script,redirect=noopjs\n||ads.example/p.gif$image,redirect=1x1.gif");
        let r = f.check(PAGE, "https://ads.example/a.js", &[Script], "get").replacement.unwrap();
        assert_eq!(r.mime, "text/javascript");
        assert!(String::from_utf8(r.body).unwrap().contains("function"));
        let r = f.check(PAGE, "https://ads.example/p.gif", &[Image], "get").replacement.unwrap();
        assert!(r.mime == "image/gif" && r.body.starts_with(b"GIF89a"));
    }

    #[test]
    fn page_filters() {
        let f = filters(
            "page.example##.ad\n##.generic\npage.example#@#.excepted\n##.excepted\n\
             page.example##div:has-text(/ad/i):upward(2)\npage.example##+js(set-constant, adblock, false)\n\
             ||page.example^$doc,csp=worker-src 'none'\n||page.example/x$csp=script-src 'self'\n###banner-id\n\
             ##.allowed\n#@#.allowed\n##.a > .b\n#@#.a > .b\n##.a > .c",
        );
        let p = f.page(PAGE);
        assert!(p.hide.contains(&".ad".to_string()));
        assert_eq!(p.procedural.len(), 1);
        assert!(p.script.contains("setConstant(\"adblock\", \"false\")"), "{}", &p.script[p.script.len() - 300..]);
        let generic = f.generic(&["generic".into(), "excepted".into(), "allowed".into()], &["banner-id".into()], &p.exceptions);
        assert_eq!(generic, [".generic", "#banner-id"]);
        assert_eq!(f.generic(&["a".into()], &[], &p.exceptions), [".a > .c"]);
        let mut csp = f.csp(PAGE);
        csp.sort();
        assert_eq!(csp, ["script-src 'self'", "worker-src 'none'"]);
        assert!(f.csp("https://other.example/").is_empty());
        assert!(f.page("https://other.example/").script.is_empty());
    }

    #[test]
    fn powerful_scriptlets_need_a_trusted_list() {
        let text = "set.example##+js(trusted-set-cookie, a, b)";
        assert!(!filters("").page("https://set.example/").script.contains("trustedSetCookie("));
        let trusted = Filters::compile(&[Source { id: "ublock-x", title: "", text, trusted: true }]);
        assert!(trusted.page("https://set.example/").script.contains("trustedSetCookie(\"a\", \"b\")"));
    }

    #[test]
    fn hosts_files() {
        let f = filters("# hosts\n127.0.0.1 localhost\n0.0.0.0 tracker.example\n");
        assert!(f.check(PAGE, "https://tracker.example/x", &[Image], "get").block);
        assert!(!f.check(PAGE, "https://localhost/x", &[Image], "get").block);
        assert!(!is_hosts_file("||a^\n0.0.0.0 b"));
    }

    #[test]
    fn cache_round_trip() {
        let data = filters("||ads.example^").serialize();
        let f = Filters::deserialize(&data).unwrap();
        assert_eq!(f.check(PAGE, "https://ads.example/", &[Script], "get").filter.unwrap().list, "List A");
        assert!(Filters::deserialize(&data[..data.len() - 5]).is_none());
        assert!(Filters::deserialize(b"filters1\xff\xff\xff\xff").is_none());
        assert!(Filters::deserialize(b"").is_none());
    }

    #[test]
    fn all_resources_are_usable() {
        let all: Vec<Resource> = serde_json::from_str(RESOURCES).unwrap();
        let mut storage = InMemoryResourceStorage::default();
        for r in all {
            let name = r.name.clone();
            storage.add_resource(r).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        }
    }
}
