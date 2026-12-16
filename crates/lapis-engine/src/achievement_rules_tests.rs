use super::*;
use crate::library_error::library_code;

fn rule(path: &str, format: &str) -> AchievementSource {
    AchievementSource {
        path: path.to_owned(),
        format: format.to_owned(),
    }
}

fn code_of(path: &str, format: &str) -> Option<&'static str> {
    check_achievement_sources(&[rule(path, format)])
        .err()
        .map(|e| library_code(&e))
}

#[test]
fn every_default_path_is_accepted() {
    for parser in lapis_saves::achievement_parsers() {
        for path in parser.default_paths() {
            assert_eq!(code_of(path, parser.id()), None, "{path}");
        }
    }
    assert_eq!(code_of("{InstallDir}/achievements.json", "gse"), None);
    assert_eq!(code_of("C:/Games/X/Stats/*.ini", "codex"), None);
    assert_eq!(code_of("~/.local/share/x/achievements.json", "gse"), None);
}

#[test]
fn unknown_formats_are_refused_first() {
    for format in ["smartSteamEmu", "GSE", "", "steam"] {
        let code = code_of("..", format);
        assert_eq!(code, Some("achievements.unknownFormat"), "{format}");
    }
}

#[test]
fn bad_patterns_are_refused() {
    let long = format!("{{InstallDir}}/{}", "a".repeat(1100));
    for path in [
        "",
        "   ",
        "{InstallDir}/../x.json",
        "{InstallDir}/./x.json",
        "{InstallDir}/**/x.json",
        "{InstallDir}/saves/",
        "{InstallDir}\\saves\\",
        "{InstallDir}//x.json",
        "saves/x.json",
        "*/x.json",
        "%APP*%/x.json",
        "{StoreUserId}/x.json",
        "%APPDATA%/{StoreUserId}/x.json",
        "{InstallDir}/x\0.json",
        long.as_str(),
    ] {
        assert_eq!(
            code_of(path, "gse"),
            Some("rules.invalidPattern"),
            "{path:?}"
        );
    }
}

#[test]
fn patterns_that_take_in_too_much_are_refused() {
    for path in [
        "%APPDATA%/*/achievements.json",
        "{InstallDir}/*/x.ini",
        "%USERPROFILE%/Documents/*.ini",
        "%APPDATA%/achievements.json",
    ] {
        assert_eq!(code_of(path, "gse"), Some("rules.tooWide"), "{path}");
    }
}

#[test]
fn a_game_holds_at_most_32_rules() {
    let one = rule("{InstallDir}/a.json", "gse");
    assert!(check_achievement_sources(&vec![one.clone(); MAX_RULES]).is_ok());

    let error = check_achievement_sources(&vec![one; MAX_RULES + 1]).unwrap_err();

    assert_eq!(library_code(&error), "rules.invalidPattern");
}

#[test]
fn the_source_label_names_the_format() {
    assert_eq!(source_label("onlineFix"), "file:onlineFix");
}

#[test]
fn shared_folders_are_refused_and_game_folders_in_them_are_not() {
    for folder in crate::refresh_wide::tests::SHARED {
        let path = format!("{folder}/*/achievements.ini");
        assert_eq!(code_of(&path, "codex"), Some("rules.tooWide"), "{path}");
    }
    let codex = "%PUBLIC%/Documents/Steam/CODEX/*/achievements.ini";
    assert_eq!(code_of(codex, "codex"), None);
    assert_eq!(code_of("%DOCUMENTS%/My Games/Foo/a.ini", "codex"), None);
}
