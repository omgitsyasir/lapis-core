use chrono::DateTime;

use super::*;

fn at(seconds: i64) -> Option<chrono::DateTime<chrono::Utc>> {
    DateTime::from_timestamp(seconds, 0)
}

fn unlock(
    name: &str,
    unlocked: bool,
    unlocked_at: Option<chrono::DateTime<chrono::Utc>>,
) -> FileUnlock {
    FileUnlock {
        api_name: name.into(),
        unlocked,
        unlocked_at,
    }
}

#[test]
fn the_object_shape_gives_every_named_entry() {
    let bytes = include_bytes!("../../fixtures/achievements/gse_object.json");

    let mut unlocks = Gse.parse(bytes).unwrap();
    unlocks.sort_by(|a, b| a.api_name.cmp(&b.api_name));

    assert_eq!(
        unlocks,
        vec![
            unlock("ACH_LOSE", false, None),
            unlock("ACH_NO_TIME", true, None),
            unlock("ACH_WIN", true, at(1_700_000_000)),
        ]
    );
}

#[test]
fn the_array_shape_unlocks_only_earned_entries() {
    let bytes = include_bytes!("../../fixtures/achievements/gse_array.json");

    let unlocks = Gse.parse(bytes).unwrap();

    assert_eq!(
        unlocks,
        vec![
            unlock("ACH_ONE", true, at(1_700_000_100)),
            unlock("ACH_TWO", false, None),
        ]
    );
}

#[test]
fn malformed_files_are_parse_errors() {
    let broken = include_bytes!("../../fixtures/achievements/broken.json");
    let shape = include_bytes!("../../fixtures/achievements/broken_shape.json");

    assert!(matches!(Gse.parse(broken), Err(ParseError::Json(_))));
    assert!(matches!(Gse.parse(shape), Err(ParseError::Shape(_))));
    assert!(matches!(Gse.parse(b"42"), Err(ParseError::Shape(_))));
    assert!(matches!(Gse.parse(b"[1]"), Err(ParseError::Shape(_))));
    assert_eq!(Gse.parse(b"\xff\xfe\x00"), Err(ParseError::NotUtf8));
}

#[test]
fn oversized_files_and_names_are_refused() {
    let huge = vec![b' '; super::super::MAX_SOURCE_BYTES + 1];
    assert_eq!(Gse.parse(&huge), Err(ParseError::TooLarge));

    let long = "A".repeat(257);
    let json =
        format!(r#"{{"{long}": {{"earned": true}}, "OK": {{"earned": true, "earned_time": -5}}}}"#);
    assert_eq!(
        Gse.parse(json.as_bytes()).unwrap(),
        vec![unlock("OK", true, None)]
    );
}

#[test]
fn too_many_entries_is_a_shape_error() {
    let entries: Vec<String> = (0..10_001)
        .map(|i| format!(r#"{{"name":"A{i}"}}"#))
        .collect();
    let json = format!("[{}]", entries.join(","));

    assert!(matches!(
        Gse.parse(json.as_bytes()),
        Err(ParseError::Shape(_))
    ));
}
