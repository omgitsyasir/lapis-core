use super::*;

#[test]
fn the_parsers_come_in_a_fixed_order() {
    let ids: Vec<&str> = achievement_parsers().iter().map(|p| p.id()).collect();

    assert_eq!(ids, ["gse", "codex", "rune", "onlineFix", "ali213"]);
    for parser in achievement_parsers() {
        assert!(!parser.display_name().is_empty());
        assert!(!parser.default_paths().is_empty());
    }
}

#[test]
fn lookup_is_by_exact_id_and_smart_steam_emu_is_not_there() {
    assert_eq!(achievement_parser("codex").map(|p| p.id()), Some("codex"));
    assert!(achievement_parser("CODEX").is_none());
    assert!(achievement_parser("smartSteamEmu").is_none());
    assert!(achievement_parser("").is_none());
}
