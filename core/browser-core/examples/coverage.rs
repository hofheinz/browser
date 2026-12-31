//! Reports which filters of the given list files the engine cannot use, and how fast it is.
//!
//!     cargo run --release --example coverage -- filters.txt easylist.txt ...
//!
//! Included files are looked up in a directory "parts" next to the list.

use adblock::lists::{ParseOptions, parse_filter};
use browser_core::filters::{Filters, Source};
use browser_core::lists;
use browser_core::rules::RequestType;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Instant;

fn main() {
    let texts: Vec<(String, String)> = std::env::args()
        .skip(1)
        .map(|p| {
            let text = std::fs::read_to_string(&p).unwrap();
            let mut files = HashMap::from([("https://x/l.txt".to_string(), text)]);
            loop {
                match lists::expand("https://x/l.txt", &files) {
                    lists::Expanded::Done(t) => return (p, t),
                    lists::Expanded::Missing(m) => {
                        for url in m {
                            let part = Path::new(&p).with_file_name("parts").join(url.rsplit('/').next().unwrap());
                            files.insert(url, std::fs::read_to_string(&part).unwrap_or_else(|e| panic!("{part:?}: {e}")));
                        }
                    }
                }
            }
        })
        .collect();

    let mut reasons: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut total = 0;
    for (_, text) in &texts {
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('!') || line.starts_with('[') || line.starts_with("# ") {
                continue;
            }
            total += 1;
            if let Err(e) = parse_filter(line, true, ParseOptions::default()) {
                reasons.entry(format!("{e:?}")).or_default().push(line.to_string());
            }
        }
    }
    println!("{total} filters, {} unusable", reasons.values().map(Vec::len).sum::<usize>());
    let mut reasons: Vec<_> = reasons.into_iter().collect();
    reasons.sort_by_key(|(_, l)| std::cmp::Reverse(l.len()));
    for (reason, lines) in reasons {
        println!("{:6} {reason}", lines.len());
        for l in lines.iter().step_by((lines.len() / 4).max(1)).take(4) {
            println!("         {}", l.chars().take(140).collect::<String>());
        }
    }

    let sources: Vec<Source> =
        texts.iter().map(|(p, t)| Source { id: p, title: p, text: t, trusted: true }).collect();
    let t = Instant::now();
    let filters = Filters::compile(&sources);
    println!("compile {:?}", t.elapsed());
    let data = filters.serialize();
    let t = Instant::now();
    let filters = Filters::deserialize(&data).unwrap();
    println!("cache {} KB, load {:?}", data.len() / 1024, t.elapsed());
    let t = Instant::now();
    let mut blocked = 0;
    for i in 0..10_000 {
        let url = format!("https://cdn{}.example.com/assets/{i}/bundle.min.js?v={i}", i % 97);
        let v = filters.check("https://www.example.org/news", &url, &[RequestType::Script, RequestType::Xhr], "get");
        blocked += usize::from(v.block);
    }
    println!("check {:?} per request, {blocked} blocked", t.elapsed() / 10_000);
    for page in ["https://www.example.org/", "https://www.youtube.com/"] {
        let t = Instant::now();
        let p = filters.page(page);
        println!("{page}: {:?}, {} selectors, {} procedural, script {} KB", t.elapsed(), p.hide.len(), p.procedural.len(), p.script.len() / 1024);
    }
}
