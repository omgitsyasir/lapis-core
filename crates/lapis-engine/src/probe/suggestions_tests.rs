use std::collections::BTreeSet;
use std::sync::Arc;

use lapis_domain::{ConfigPathRule, Os, RuleSuggestion, SavePathRule};

use super::manifest_tests::YAML;
use crate::test_support::Bed;
use crate::{FixtureManifest, LapisEngine, ProbeTarget};

async fn with_manifest(bed: &Bed) -> LapisEngine {
    let mut config = bed.config();
    config.manifest_fetcher = Arc::new(FixtureManifest::new(YAML, "\"v1\""));
    LapisEngine::open(config).await.unwrap().0
}

fn config(path: &str) -> ConfigPathRule {
    ConfigPathRule {
        path: path.to_owned(),
        snapshot: false,
    }
}

#[tokio::test]
async fn markers_suggest_the_default_paths_of_their_formats() {
    let bed = Bed::new();
    let id = bed.game(70);
    for rel in [
        "Game.exe",
        "steam_settings/x.txt",
        "codex.ini",
        "steam_emu.ini",
    ] {
        bed.put(&format!("pack/{rel}"), "MZ");
    }
    bed.put("pack/OnlineFix.ini", "x");
    bed.put("pack/sub/ALI213.ini", "x");
    let (engine, _) = bed.open().await;

    let probe = engine
        .probe_game_folder(ProbeTarget::Path(bed.path("pack")))
        .await
        .unwrap();
    let sources = &probe.suggested_achievement_sources;
    let formats: BTreeSet<&str> = sources.iter().map(|s| s.rule.format.as_str()).collect();
    assert_eq!(
        formats,
        BTreeSet::from(["gse", "codex", "rune", "onlineFix", "ali213"])
    );
    for format in engine.achievement_formats() {
        for path in &format.default_paths {
            let path = path.replace("{InstallDir}/Profile", "{InstallDir}/sub/Profile");
            let found = sources
                .iter()
                .find(|s| s.rule.path == path && s.rule.format == format.id);
            let reason = &found.unwrap_or_else(|| panic!("{path}")).reason;
            assert!(reason.starts_with("found ") && reason.ends_with(" in the install folder"));
        }
    }
    let ali = sources.iter().find(|s| s.rule.format == "ali213").unwrap();
    assert_eq!(ali.reason, "found sub/ALI213.ini in the install folder");
    assert_eq!(probe.suggestion_warnings, ["saveManifest.unavailable"]);
    let rules = sources.iter().map(|s| s.rule.clone()).collect();
    engine.set_achievement_sources(id, rules).await.unwrap();
    engine.shutdown().await;
}

#[tokio::test]
async fn config_files_near_the_exe_are_suggested_as_the_setter_takes_them() {
    let bed = Bed::new();
    let id = bed.game(70);
    bed.put("pack/bin/Game.exe", "MZ");
    for rel in [
        "root.ini",
        "bin/game.cfg",
        "bin/cfg/settings.json",
        "far/a/away.ini",
    ] {
        bed.put(&format!("pack/{rel}"), "x");
    }
    for rel in [
        "desktop.ini",
        "codex.ini",
        "steam_settings/x.ini",
        "bin/steam_settings/y.ini",
    ] {
        bed.put(&format!("pack/{rel}"), "x");
    }
    let (engine, _) = bed.open().await;
    let probe = engine
        .probe_game_folder(ProbeTarget::Path(bed.path("pack")))
        .await
        .unwrap();
    let found: Vec<(&str, &str)> = probe
        .suggested_config_paths
        .iter()
        .map(|s| (s.rule.path.as_str(), s.reason.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            ("{InstallDir}/root.ini", "config file in the install folder"),
            ("{InstallDir}/bin/game.cfg", "config file near bin/Game.exe"),
            (
                "{InstallDir}/bin/cfg/settings.json",
                "config file near bin/Game.exe"
            ),
        ]
    );
    let rules: Vec<_> = probe
        .suggested_config_paths
        .iter()
        .map(|s| s.rule.clone())
        .collect();
    assert!(rules.iter().all(|r| !r.snapshot));
    engine.set_config_paths(id, rules).await.unwrap();

    for i in 0..20 {
        bed.put(&format!("many/c{i:02}.ini"), "x");
    }
    let probe = engine
        .probe_game_folder(ProbeTarget::Path(bed.path("many")))
        .await
        .unwrap();
    assert_eq!(probe.suggested_config_paths.len(), 16);
    engine.shutdown().await;
}

#[tokio::test]
async fn what_the_game_holds_is_not_suggested_and_the_first_reason_stays() {
    let bed = Bed::new();
    let id = bed.seed(70, |game| {
        game.config_paths = vec![config("{InstallDir}/video.ini")];
        game.suggested_config_paths = vec![
            RuleSuggestion::new(config("{InstallDir}/cfg.ini"), "metadata:steam: settings"),
            RuleSuggestion::new(config("{InstallDir}/video.ini"), "metadata:steam: held"),
        ];
    });
    bed.put("games/70/cfg.ini", "x");
    let (engine, _) = bed.open().await;
    let before = engine.game(id).await.unwrap().unwrap();

    let found = engine.suggestions(id).await.unwrap();
    let paths: Vec<_> = found
        .config_paths
        .iter()
        .map(|s| s.rule.path.as_str())
        .collect();
    assert_eq!(paths, ["{InstallDir}/cfg.ini"]);
    assert_eq!(found.config_paths[0].reason, "metadata:steam: settings");
    assert_eq!(engine.game(id).await.unwrap().unwrap(), before);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_game_not_installed_gets_manifest_suggestions_without_a_walk() {
    let bed = Bed::new();
    let hollow = bed.seed(71, |game| {
        game.title = "Hollow Knight".into();
        game.install_dir = None;
        game.state = lapis_domain::GameState::Catalog;
    });
    let witcher = bed.seed(72, |game| game.title = "Witcher 3 GOTY".into());
    let shared = bed.seed(73, |game| game.title = "Shared Folder Game".into());
    bed.put("games/72/codex.ini", "x");
    let engine = with_manifest(&bed).await;
    let before = engine.game(hollow).await.unwrap().unwrap();

    let found = engine.suggestions(hollow).await.unwrap();
    assert!(found.achievement_sources.is_empty() && found.warnings.is_empty());
    let rule = |path: &str, os: Os| SavePathRule::file(path, vec![os]);
    let saves: Vec<_> = found.save_paths.iter().map(|s| s.rule.clone()).collect();
    for expected in [
        rule("%LOCALLOW%/Team Cherry/Hollow Knight", Os::Windows),
        rule(
            "$XDG_CONFIG_HOME/unity3d/Team Cherry/Hollow Knight",
            Os::Linux,
        ),
        rule(
            "~/Library/Application Support/unity.Team Cherry.Hollow Knight",
            Os::Macos,
        ),
    ] {
        assert!(saves.contains(&expected), "{expected:?} in {saves:?}");
    }
    assert_eq!(saves.len(), 3, "the config-tagged file is not a save");
    assert!(
        found
            .save_paths
            .iter()
            .all(|s| s.reason == "Ludusavi manifest: Hollow Knight")
    );
    assert!(
        found.config_paths.is_empty(),
        "a store token is never a config rule"
    );
    assert_eq!(engine.game(hollow).await.unwrap().unwrap(), before);

    let found = engine.suggestions(witcher).await.unwrap();
    let settings = config("%DOCUMENTS%/The Witcher 3/user.settings");
    let from_manifest = found
        .config_paths
        .iter()
        .find(|s| s.rule == settings)
        .unwrap();
    assert_eq!(
        from_manifest.reason,
        "Ludusavi manifest: The Witcher® 3: Wild Hunt"
    );
    let saves: Vec<_> = found
        .save_paths
        .iter()
        .map(|s| s.rule.path.as_str())
        .collect();
    assert_eq!(saves, ["%DOCUMENTS%/The Witcher 3/gamesaves"]);
    assert_eq!(found.achievement_sources[0].rule.format, "codex");

    let found = engine.suggestions(shared).await.unwrap();
    let saves: Vec<_> = found
        .save_paths
        .iter()
        .map(|s| s.rule.path.as_str())
        .collect();
    assert_eq!(saves, ["%APPDATA%/SharedGame/saves"]);
    engine.shutdown().await;
}
