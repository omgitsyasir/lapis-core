use chrono::{DateTime, Utc};

use super::*;

fn at(seconds: i64) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp(seconds, 0)
}

fn unlock(name: &str, unlocked: bool, unlocked_at: Option<DateTime<Utc>>) -> FileUnlock {
    FileUnlock {
        api_name: name.into(),
        unlocked,
        unlocked_at,
    }
}

#[test]
fn codex_skips_its_header_section() {
    let bytes = include_bytes!("../../fixtures/achievements/codex.ini");

    assert_eq!(
        CODEX.parse(bytes).unwrap(),
        vec![
            unlock("ACH_WIN", true, at(1_700_000_200)),
            unlock("ACH_LOSE", false, None),
        ]
    );
}

#[test]
fn codex_reads_utf16_files() {
    let bytes = include_bytes!("../../fixtures/achievements/codex_utf16.ini");

    assert_eq!(
        CODEX.parse(bytes).unwrap(),
        vec![
            unlock("ACH_UTF", true, at(1_700_000_200)),
            unlock("ACH_LOSE", false, None),
        ]
    );
}

#[test]
fn rune_reads_the_codex_keys_without_case() {
    let bytes = include_bytes!("../../fixtures/achievements/rune.ini");

    assert_eq!(
        RUNE.parse(bytes).unwrap(),
        vec![
            unlock("ACH_RUNE", true, at(1_700_000_300)),
            unlock("ACH_LOCKED", false, None),
        ]
    );
}

#[test]
fn online_fix_reads_achieved_and_timestamp() {
    let bytes = include_bytes!("../../fixtures/achievements/onlinefix.ini");

    assert_eq!(
        ONLINE_FIX.parse(bytes).unwrap(),
        vec![
            unlock("ACH_FIX", true, at(1_700_000_400)),
            unlock("ACH_FIX_LOCKED", false, None),
        ]
    );
}

#[test]
fn ali213_reads_either_key_family() {
    let bytes = include_bytes!("../../fixtures/achievements/ali213.ini");

    assert_eq!(
        ALI213.parse(bytes).unwrap(),
        vec![
            unlock("ACH_ALI", true, at(1_700_000_500)),
            unlock("ACH_ALT", true, at(1_700_000_600)),
            unlock("ACH_ALI_LOCKED", false, None),
        ]
    );
}

#[test]
fn malformed_ini_files_are_parse_errors() {
    let bytes = include_bytes!("../../fixtures/achievements/broken.ini");

    for format in [&CODEX, &RUNE, &ONLINE_FIX, &ALI213] {
        assert!(matches!(
            format.parse(bytes),
            Err(ParseError::Ini { line: 3, .. })
        ));
        assert_eq!(format.parse(b"\xC3\x28"), Err(ParseError::NotUtf8));
    }
}
