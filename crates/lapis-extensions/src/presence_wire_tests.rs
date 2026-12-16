use std::path::Path;

use serde_json::{Value, json};

use super::*;

fn ok() -> Value {
    json!({
        "format": "plain", "language": "de-DE",
        "tokens": {"menu": "Hauptmenue", "level": "Stufe"},
        "fallback": {"language": "en", "tokens": {"menu": "Main menu"}},
        "fetchedAtMs": 1_700_000_000_000_i64, "maxAgeSeconds": 3600,
        "unknownMember": [1, 2]
    })
}

fn empty_with(format: &str, max_age: u64) -> PresenceText {
    PresenceText {
        format: format.into(),
        language: "de-DE".into(),
        tokens: BTreeMap::new(),
        fallback: None,
        fetched_at_ms: 1_700_000_000_000,
        max_age_seconds: max_age,
    }
}

#[test]
fn the_request_line_has_the_documented_params() {
    let request = PresenceTextRequest {
        external_id: "ex-1".into(),
        language: "de-DE".into(),
    };
    let line = presence_line("metadata:example", &request, Path::new("/data/x")).unwrap();
    let written: Value = serde_json::from_slice(&line).unwrap();
    assert_eq!(
        written,
        json!({"jsonrpc": "2.0", "id": 1, "method": "presenceText", "params": {
            "protocolVersion": 1, "capability": "metadata:example", "externalId": "ex-1",
            "language": "de-DE", "dataDir": "/data/x"}})
    );
}

#[test]
fn a_full_answer_is_read_and_unknown_members_are_ignored() {
    let read = read_presence(&ok());
    assert_eq!(read.format, "plain");
    assert_eq!(read.language, "de-DE");
    assert_eq!(read.tokens["level"], "Stufe");
    assert_eq!(
        read.fallback.as_ref().map(|t| t.language.as_str()),
        Some("en")
    );
    assert_eq!(read.fetched_at_ms, 1_700_000_000_000);
    assert_eq!(read.max_age_seconds, 3600);
    assert!(read.within_limits() && read.has_tokens());
}

#[test]
fn an_english_only_answer_has_no_fallback_and_absent_members_default() {
    let read = read_presence(&json!({"format": "plain", "language": "en",
        "tokens": {"menu": "Main menu"}}));
    assert_eq!(read.fallback, None);
    assert_eq!(read.fetched_at_ms, 0);
    assert_eq!(read.max_age_seconds, 86_400);
    let null_fallback = read_presence(&json!({"format": "p", "language": "en",
        "tokens": {"a": "b"}, "fallback": null}));
    assert_eq!(null_fallback.fallback, None);
    assert!(null_fallback.has_tokens());
}

#[test]
fn an_empty_answer_stays_empty_and_keeps_its_max_age() {
    let read = read_presence(
        &json!({"format": "plain", "language": "de-DE", "tokens": {},
        "fetchedAtMs": 1_700_000_000_000_i64, "maxAgeSeconds": 600}),
    );
    assert_eq!(read, empty_with("plain", 600));
    assert!(!read.has_tokens());
}

#[test]
fn each_breach_gives_an_empty_answer_with_its_max_age() {
    let with = |change: &dyn Fn(&mut Value)| {
        let mut result = ok();
        change(&mut result);
        read_presence(&result)
    };
    let cases = [
        with(&|r| r["tokens"]["menu"] = json!("v".repeat(1025))),
        with(&|r| r["tokens"][&"n".repeat(129)] = json!("v")),
        with(&|r| {
            let many: Map<String, Value> =
                (0..4097).map(|i| (format!("t{i}"), json!("v"))).collect();
            r["tokens"] = Value::Object(many);
        }),
        with(&|r| r["fallback"]["tokens"]["menu"] = json!("v".repeat(1025))),
        with(&|r| r["tokens"]["menu"] = json!(5)),
        with(&|r| r["fallback"]["tokens"]["menu"] = json!(null)),
        with(&|r| r["fallback"] = json!("en")),
        with(&|r| {
            // 1100 tokens of 1000 bytes: each within its limit, the whole over 1 MiB.
            let many: Map<String, Value> = (0..1100)
                .map(|i| (format!("t{i}"), json!("v".repeat(1000))))
                .collect();
            r["tokens"] = Value::Object(many);
        }),
    ];
    for (n, read) in cases.iter().enumerate() {
        assert_eq!(read, &empty_with("plain", 3600), "case {n}");
    }
}

#[test]
fn a_missing_format_or_a_result_that_is_not_an_object_is_empty() {
    let no_format = read_presence(&json!({"language": "de", "tokens": {"a": "b"},
        "maxAgeSeconds": 60}));
    assert_eq!(no_format.format, "");
    assert!(!no_format.has_tokens());
    assert_eq!(no_format.max_age_seconds, 60);
    assert_eq!(read_presence(&json!([1])).max_age_seconds, 86_400);
    assert_eq!(presence(json!("x")).unwrap().tokens.len(), 0);
}

#[test]
fn the_max_age_is_capped_at_seven_days_and_zero_is_kept() {
    let aged = |age: Value| {
        let mut result = ok();
        result["maxAgeSeconds"] = age;
        read_presence(&result).max_age_seconds
    };
    assert_eq!(aged(json!(10_000_000)), 604_800);
    assert_eq!(aged(json!(0)), 0);
    assert_eq!(aged(json!(-5)), 86_400);
    assert_eq!(aged(json!("soon")), 86_400);
}
