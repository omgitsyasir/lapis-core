use lapis_domain::ConfigPathRule;

use super::*;
use crate::library_error::library_code;

fn rule(path: &str, snapshot: bool) -> ConfigPathRule {
    ConfigPathRule {
        path: path.to_owned(),
        snapshot,
    }
}

fn code_of(rules: &[ConfigPathRule]) -> Option<&'static str> {
    check_config_paths(rules).err().map(|e| library_code(&e))
}

#[test]
fn plain_and_file_name_patterns_are_accepted() {
    for path in [
        "{InstallDir}/cfg/settings.ini",
        "{InstallDir}/cfg/*.ini",
        "%APPDATA%/Game/config.json",
        "~/.config/game/*.cfg",
    ] {
        assert_eq!(code_of(&[rule(path, true)]), None, "{path}");
    }
}

#[test]
fn bad_patterns_are_refused() {
    for path in [
        "",
        "  ",
        "cfg/settings.ini",
        "{InstallDir}/../x.ini",
        "{InstallDir}/**/x.ini",
        "{InstallDir}/cfg/",
        "{StoreUserId}/x.ini",
        "%APPDATA%/{StoreUserId}/x.ini",
    ] {
        let code = code_of(&[rule(path, false)]);
        assert_eq!(code, Some("rules.invalidPattern"), "{path:?}");
    }
    let store = check_config_paths(&[rule("%APPDATA%/{StoreUserId}/x.ini", false)]);
    let message = store.unwrap_err().to_string();
    assert!(message.contains("can't name config files"), "{message}");
}

#[test]
fn a_snapshotted_rule_has_wildcards_only_in_its_file_name() {
    let path = "{InstallDir}/profiles/*/settings.ini";
    assert_eq!(code_of(&[rule(path, true)]), Some("rules.invalidPattern"));
    assert_eq!(code_of(&[rule(path, false)]), None);
}

#[test]
fn patterns_that_take_in_too_much_are_refused() {
    for path in ["%APPDATA%/*.ini", "{InstallDir}/*"] {
        assert_eq!(
            code_of(&[rule(path, false)]),
            Some("rules.tooWide"),
            "{path}"
        );
    }
}

#[test]
fn counts_and_duplicates_are_refused() {
    let many: Vec<_> = (0..33)
        .map(|i| rule(&format!("{{InstallDir}}/cfg/{i}.ini"), false))
        .collect();
    assert_eq!(code_of(&many[..32]), None);
    assert_eq!(code_of(&many), Some("rules.invalidPattern"));

    let twice = [
        rule("{InstallDir}/a.ini", false),
        rule("{InstallDir}/a.ini", true),
    ];
    assert_eq!(code_of(&twice), Some("rules.invalidPattern"));
}
