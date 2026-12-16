use std::collections::BTreeMap;

use super::*;

fn text(tokens: BTreeMap<String, String>) -> PresenceText {
    PresenceText {
        format: "plain".into(),
        language: "en".into(),
        tokens,
        fallback: None,
        fetched_at_ms: 0,
        max_age_seconds: 0,
    }
}

fn one(name: &str, value: &str) -> BTreeMap<String, String> {
    BTreeMap::from([(name.to_owned(), value.to_owned())])
}

#[test]
fn limits_hold_at_the_bound_and_fail_over_it() {
    let many = |n: usize| (0..n).map(|i| (format!("t{i}"), "v".to_owned())).collect();
    assert!(text(many(MAX_PRESENCE_TOKENS)).within_limits());
    assert!(!text(many(MAX_PRESENCE_TOKENS + 1)).within_limits());

    assert!(text(one(&"n".repeat(128), "v")).within_limits());
    assert!(!text(one(&"n".repeat(129), "v")).within_limits());

    assert!(text(one("n", &"v".repeat(1024))).within_limits());
    assert!(!text(one("n", &"v".repeat(1025))).within_limits());
}

#[test]
fn the_fallback_table_is_held_to_the_same_limits() {
    let mut doc = text(one("a", "b"));
    doc.fallback = Some(PresenceTable {
        language: "en".into(),
        tokens: one("n", &"v".repeat(1025)),
    });
    assert!(!doc.within_limits());
}

#[test]
fn has_tokens_looks_at_the_fallback_too() {
    let mut doc = text(BTreeMap::new());
    assert!(!doc.has_tokens());
    doc.fallback = Some(PresenceTable {
        language: "en".into(),
        tokens: BTreeMap::new(),
    });
    assert!(!doc.has_tokens());
    doc.fallback = Some(PresenceTable {
        language: "en".into(),
        tokens: one("a", "b"),
    });
    assert!(doc.has_tokens());
    assert!(text(one("a", "b")).has_tokens());
}

#[test]
fn max_age_defaults_is_capped_and_may_be_zero() {
    assert_eq!(capped_max_age(None), 86_400);
    assert_eq!(capped_max_age(Some(0)), 0);
    assert_eq!(capped_max_age(Some(3600)), 3600);
    assert_eq!(capped_max_age(Some(MAX_MAX_AGE)), MAX_MAX_AGE);
    assert_eq!(capped_max_age(Some(u64::MAX)), 7 * 86_400);
}

#[test]
fn the_wire_form_is_camel_case_and_skips_an_absent_fallback() {
    let value = serde_json::to_value(text(one("a", "b"))).unwrap();
    assert_eq!(value["fetchedAtMs"], 0);
    assert_eq!(value["maxAgeSeconds"], 0);
    assert!(value.get("fallback").is_none());
}
