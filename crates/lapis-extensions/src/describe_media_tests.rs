use serde_json::{Value, json};

use super::*;

const SCHEMA: &str = include_str!("../../../protocol/v1/lapis-describe.schema.json");

fn sample() -> Value {
    json!({
        "logo": {"file": "logo.png"},
        "screenshots": [
            {"full": {"remoteUrl": "https://e.invalid/s1.jpg"}, "thumb": {"file": "t1.jpg"}},
            {"full": {"file": "s2.png"}}
        ],
        "trailers": [
            {"name": "Launch", "poster": {"file": "p.png"}, "webm": "https://e.invalid/a.webm"},
            {"hls": "https://e.invalid/a.m3u8"}
        ]
    })
}

fn valid(instance: &Value) -> bool {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    jsonschema::validator_for(&schema)
        .unwrap()
        .is_valid(instance)
}

#[test]
fn an_old_provider_result_has_no_media() {
    let parsed = description(json!({"artwork": []})).unwrap();
    assert_eq!(parsed.logo, None);
    assert!(parsed.screenshots.is_empty());
    assert!(parsed.trailers.is_empty());
}

#[test]
fn media_members_parse_in_camel_case() {
    let parsed = description(sample()).unwrap();

    assert_eq!(parsed.logo.unwrap().file.as_deref(), Some("logo.png"));
    assert_eq!(parsed.screenshots.len(), 2);
    let first = &parsed.screenshots[0];
    assert_eq!(
        first.full.remote_url.as_deref(),
        Some("https://e.invalid/s1.jpg")
    );
    assert_eq!(
        first.thumb.as_ref().unwrap().file.as_deref(),
        Some("t1.jpg")
    );
    assert_eq!(parsed.screenshots[1].thumb, None);
    assert_eq!(
        parsed.trailers[0].poster.as_ref().unwrap().file.as_deref(),
        Some("p.png")
    );
    assert_eq!(
        parsed.trailers[0].webm.as_deref(),
        Some("https://e.invalid/a.webm")
    );
    assert_eq!(
        parsed.trailers[1].hls.as_deref(),
        Some("https://e.invalid/a.m3u8")
    );
}

#[test]
fn the_schema_accepts_a_sample_and_refuses_a_bad_shape() {
    assert!(valid(&sample()));
    assert!(valid(&json!({})));

    let mut bad = sample();
    bad["screenshots"] = json!({"full": {"file": "a.png"}});
    assert!(!valid(&bad));

    let mut no_stream = sample();
    no_stream["trailers"] = json!([{"name": "x"}]);
    assert!(!valid(&no_stream));
}
