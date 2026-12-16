//! The fixtures under `protocol/v1/fixtures/sidecar/presenceText/`: `fixture_tests.rs` checks
//! that the host writes each request and reads each answer; this checks what it reads.

use serde_json::Value;

use crate::fixture_tests::fixtures;
use crate::presence_wire::read_presence;

fn answer(file: &str) -> Value {
    let name = format!("presenceText/{file}.json");
    let all = fixtures();
    let (_, fixture) = all.iter().find(|(n, _)| *n == name).unwrap();
    fixture["exchange"][1]["expect"].clone()
}

#[test]
fn every_presence_text_fixture_is_here() {
    let names: Vec<_> = fixtures()
        .into_iter()
        .map(|(name, _)| name)
        .filter(|name| name.starts_with("presenceText/"))
        .collect();
    assert_eq!(
        names,
        [
            "presenceText/empty.json",
            "presenceText/english.json",
            "presenceText/ok.json",
            "presenceText/over-limit.json",
            "presenceText/unsupported.json"
        ]
    );
}

#[test]
fn ok_and_english_are_read_as_the_provider_gave_them() {
    let read = read_presence(&answer("ok")["result"]);
    assert!(read.has_tokens() && read.within_limits());
    assert_eq!(read.tokens["menu"], "Hauptmenue");
    assert_eq!(read.fallback.unwrap().tokens["boss"], "Fighting a boss");
    assert_eq!(
        (read.fetched_at_ms, read.max_age_seconds),
        (1_766_000_000_000, 3600)
    );

    let english = read_presence(&answer("english")["result"]);
    assert_eq!(english.fallback, None);
    assert_eq!(english.max_age_seconds, 86_400);
    assert!(english.has_tokens());
}

#[test]
fn empty_and_over_limit_are_negative_results_with_their_max_age() {
    let empty = read_presence(&answer("empty")["result"]);
    assert!(!empty.has_tokens());
    assert_eq!(
        (empty.format.as_str(), empty.max_age_seconds),
        ("plain", 600)
    );

    let over = read_presence(&answer("over-limit")["result"]);
    assert!(!over.has_tokens());
    assert_eq!(over.max_age_seconds, 7200);
    assert_eq!(over.fetched_at_ms, 1_766_000_000_000);
}

#[test]
fn unsupported_is_method_not_found() {
    let error = &answer("unsupported")["error"];
    assert_eq!(error["code"], -32601);
}
