//! Compares rule evaluation with uBlock Origin. The vectors come from `tools/dev/gen_ubo_vectors.mjs`.

use browser_core::rules::{Action, RequestType, Rule, RuleSet};
use browser_core::switches::{Switch, SwitchSet};
use serde_json::Value;

fn strings(v: &Value) -> Vec<&str> {
    v.as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect()
}

#[test]
fn matches_ubo() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("../../testdata/ubo_rules.json")).unwrap();
    let (mut checked, mut decided) = (0, 0);
    for case in &cases {
        let mut rules = RuleSet::default();
        for line in strings(&case["rules"]).into_iter().chain(strings(&case["urlRules"])) {
            let rule = Rule::parse(line).unwrap_or_else(|e| panic!("{line}: {e}"));
            assert_eq!(rule.to_string(), line);
            rules.insert(&rule);
        }
        let mut switches = SwitchSet::default();
        for line in strings(&case["switches"]) {
            switches.insert(&Switch::parse(line).unwrap());
        }

        let mut check = |what: &Value, got: Option<Action>, expected: &Value| {
            assert_eq!(got.map(Action::as_str), expected.as_str(), "{what}\n{case}");
            checked += 1;
            decided += usize::from(got.is_some());
        };
        for r in case["requests"].as_array().unwrap() {
            let kind = RequestType::parse(r[2].as_str().unwrap()).unwrap();
            let got = rules.evaluate(r[0].as_str().unwrap(), r[1].as_str().unwrap(), kind);
            check(r, got.map(|m| m.action), &r[3]);
        }
        for r in case["urls"].as_array().unwrap() {
            let kind = RequestType::parse(r[2].as_str().unwrap()).unwrap();
            let got = rules.evaluate_url(r[0].as_str().unwrap(), r[1].as_str().unwrap(), kind);
            check(r, got.map(|m| m.action), &r[3]);
        }
        for f in case["flags"].as_array().unwrap() {
            let v = switches.get(f[0].as_str().unwrap(), f[1].as_str().unwrap());
            assert_eq!(v.from.map(|_| v.value == "true"), f[2].as_bool(), "{f}\n{case}");
        }
    }
    assert!(checked > 4000 && decided * 4 > checked, "{decided} of {checked} decided");
}
