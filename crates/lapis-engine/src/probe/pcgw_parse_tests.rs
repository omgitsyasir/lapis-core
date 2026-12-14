use lapis_domain::Os;

use super::pcgw_parse::{MAX_ENTRIES, parse_entries, parse_page};
use super::wiki::WikiError;
use crate::probe_dto::SuggestedKind;

const BY_APPID: &str = include_str!("../../tests/fixtures/pcgw/cargo_by_appid.json");
const BY_TITLE: &str = include_str!("../../tests/fixtures/pcgw/cargo_by_title.json");
const EMPTY: &str = include_str!("../../tests/fixtures/pcgw/cargo_empty.json");
const WIKITEXT: &str = include_str!("../../tests/fixtures/pcgw/parse_wikitext.json");

#[test]
fn cargo_answers_give_the_first_page() {
    assert_eq!(parse_page(BY_APPID).unwrap().as_deref(), Some("Celeste"));
    assert_eq!(
        parse_page(BY_TITLE).unwrap().as_deref(),
        Some("Hollow Knight")
    );
    assert_eq!(parse_page(EMPTY).unwrap(), None);
}

#[test]
fn wikitext_gives_saves_and_configs_with_nested_variables_intact() {
    let entries = parse_entries(WIKITEXT).unwrap();
    let raws: Vec<(SuggestedKind, Os, &str)> = entries
        .iter()
        .map(|e| (e.kind, e.os, e.raw.as_str()))
        .collect();
    use SuggestedKind::{Config, Save};
    assert_eq!(
        raws,
        [
            (Config, Os::Windows, "{{P|game}}\\Saves\\settings.celeste"),
            (
                Config,
                Os::Linux,
                "{{P|xdgdatahome}}/Celeste/Saves/settings.celeste"
            ),
            (Save, Os::Windows, "{{p|localappdata}}\\Celeste\\Saves"),
            (
                Save,
                Os::Windows,
                "{{p|userprofile}}\\Documents\\Celeste\\{{p|uid}}\\slot.sav"
            ),
            (Save, Os::Windows, "{{p|game}}\\Saves\\*.celeste"),
            (Save, Os::Linux, "{{p|xdgdatahome}}/Celeste/Saves/*.celeste"),
            (Save, Os::Linux, "{{p|xdgdatahome}}/Celeste/Saves"),
            (
                Save,
                Os::Windows,
                "{{p|steam}}\\userdata\\{{p|uid}}\\504230\\remote"
            ),
            (
                Save,
                Os::Windows,
                "{{p|hkcu}}\\Software\\Extremely OK Games\\Celeste"
            ),
        ]
    );
}

#[test]
fn malformed_bodies_are_bad_responses() {
    for body in ["", "not json", "{}", r#"{"cargoquery":1}"#] {
        assert!(
            matches!(parse_page(body), Err(WikiError::BadResponse(_))),
            "{body}"
        );
    }
    for body in ["nope", "{}", r#"{"error":{"code":"x"}}"#] {
        assert!(
            matches!(parse_entries(body), Err(WikiError::BadResponse(_))),
            "{body}"
        );
    }
    let missing = r#"{"error":{"code":"missingtitle"}}"#;
    assert!(matches!(
        parse_entries(missing),
        Err(WikiError::NotFound(_))
    ));
    // An unclosed template ends the scan without a panic.
    let torn = r#"{"parse":{"wikitext":"{{Game data/saves|Windows|{{p|game}}\\a"}}"#;
    assert!(parse_entries(torn).unwrap().is_empty());
}

#[test]
fn more_than_the_limit_is_truncated() {
    let rows: String = (0..100)
        .map(|i| format!("{{{{Game data/saves|Windows|{{{{p|game}}}}\\\\s{i}}}}}\n"))
        .collect();
    let body = serde_json::json!({ "parse": { "wikitext": rows } }).to_string();
    assert_eq!(parse_entries(&body).unwrap().len(), MAX_ENTRIES);
}
