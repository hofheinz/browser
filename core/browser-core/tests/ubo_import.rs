//! The output of `tools/ubo_import.py` must be accepted by the store.

use browser_core::rules::{Action, RequestType};
use browser_core::store::{Decision, Store};

#[test]
fn accepts_converted_backup() {
    let file = include_str!("../../testdata/ubo_import.records.jsonl");
    let mut store = Store::new("test");
    let summary = store.import(file, false, false, 1_798_740_000_000).unwrap();
    assert_eq!(summary.errors, Vec::<String>::new());
    assert_eq!(summary.changed.values().sum::<usize>(), file.lines().count() - 1);

    assert_eq!(store.switch("no-scripting", "www.news.example").value, "true");
    assert_eq!(store.trusted("https://xn--bcher-kva.example/"), Some("xn--bcher-kva.example"));
    assert!(store.trusted("https://shop.example/checkout/1").is_some());
    assert!(store.trusted("https://math.uni.example/").is_some());
    assert_eq!(store.user_filters().lines().count(), 3);
    let decision = store.decide("https://a.org/", "https://frame.example/", RequestType::Frame);
    assert!(matches!(decision, Decision::Rule(m) if m.action == Action::Block));

    let reloaded = Store::load(&store.save(), "test").unwrap();
    assert_eq!(reloaded.save(), store.save());
}
