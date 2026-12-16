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

#[tokio::test]
async fn a_rule_whose_anchor_this_device_lacks_matches_nothing_quietly() {
    use lapis_domain::{DiagnosticFilter, Os};
    use lapis_saves::HostEnv;

    use crate::LapisEngine;
    use crate::test_support::{Bed, request};

    let bed = Bed::new();
    let xdg = rule("$XDG_CONFIG_HOME/game/*.ini", true);
    let id = bed.seed(70, |game| game.config_paths = vec![xdg.clone()]);
    let (engine, _) = bed.open().await;
    let tested = engine.test_config_path(id, xdg).await.unwrap();
    assert!(tested.matched_files.is_empty() && tested.total_bytes == 0);
    engine.snapshot_saves(request(id)).await.unwrap();
    let filter = DiagnosticFilter {
        game: Some(id),
        ..Default::default()
    };
    assert_eq!(engine.diagnostics(filter.clone()).await.unwrap(), []);
    engine.shutdown().await;

    let mut config = bed.config();
    config.host = Some(HostEnv::new(Os::Linux, bed.path("home")));
    let (engine, _) = LapisEngine::open(config).await.unwrap();
    let appdata = rule("%APPDATA%/Game/*.ini", false);
    let tested = engine.test_config_path(id, appdata).await.unwrap();
    assert!(tested.matched_files.is_empty());
    assert_eq!(engine.diagnostics(filter).await.unwrap(), []);
    engine.shutdown().await;
}

#[test]
fn shared_folders_are_too_wide_for_config_rules() {
    for folder in crate::refresh_wide::tests::SHARED {
        for path in [format!("{folder}/*"), format!("{folder}/*.ini")] {
            assert_eq!(
                code_of(&[rule(&path, false)]),
                Some("rules.tooWide"),
                "{path}"
            );
        }
    }
    assert_eq!(
        code_of(&[rule("%DOCUMENTS%/My Games/Foo/*.ini", false)]),
        None
    );
}
