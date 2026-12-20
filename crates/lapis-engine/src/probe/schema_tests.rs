//! The DTOs, serialized, against `protocol/v1/lapis-probe.schema.json`.

use std::path::PathBuf;

use chrono::{TimeZone, Utc};
use lapis_domain::{
    AchievementSource, ConfigPathRule, ExeCandidate, FeatureSource, GameProbe, Os, RuleSuggestion,
    RuleSuggestions, SavePathKind, SavePathRule, SteamFeatures, SteamworksInfo,
};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::probe_dto::{
    ManifestSource, MatchedBy, ProbeTarget, SaveSuggestions, SuggestedKind, SuggestedRule,
    SuggestionProvider, WikiSource,
};

const SCHEMA: &str = include_str!("../../../../protocol/v1/lapis-probe.schema.json");

fn check(definition: &str, value: &impl Serialize) -> Value {
    let instance = serde_json::to_value(value).unwrap();
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    let wrapper = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$defs": schema["$defs"],
        "$ref": format!("#/$defs/{definition}"),
    });
    let validator = jsonschema::validator_for(&wrapper).unwrap();
    let errors: Vec<String> = validator
        .iter_errors(&instance)
        .map(|e| format!("{}: {e}", e.instance_path()))
        .collect();
    assert!(errors.is_empty(), "{errors:#?}\n{instance}");
    instance
}

fn probe() -> GameProbe {
    GameProbe {
        exe_candidates: vec![ExeCandidate {
            path: "Game.exe".into(),
            score: 90,
            reasons: vec!["name-exact +50".into()],
            product_name: Some("Game".into()),
            file_version: Some("1.0.0.0".into()),
            size_bytes: 1234,
        }],
        steamworks: Some(SteamworksInfo {
            dll: "steam_api64.dll".into(),
            dll_version: Some("8.60.0.0".into()),
            sdk_version: Some(">=1.50".into()),
            interfaces: vec!["SteamUser023".into()],
            features: SteamFeatures {
                achievements: true,
                ..Default::default()
            },
            feature_source: FeatureSource::Game,
            libraries: vec!["steam_api64.dll".into(), "bin/steam_api.dll".into()],
        }),
        anti_cheat: vec!["BattlEye".into()],
        launchers: vec!["EA app".into()],
        will_use_emu: true,
        probed_at: Some(Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap()),
        suggested_save_paths: suggestions().save_paths,
        suggested_achievement_sources: suggestions().achievement_sources,
        suggested_config_paths: suggestions().config_paths,
        suggestion_warnings: vec!["wiki.unavailable".into()],
        detected_app_id: Some("480".into()),
        app_id_source: Some("steam_appid.txt".into()),
        build_id: Some("12345".into()),
        variant: Some(lapis_domain::GameVariant {
            kind: "clean".into(),
            markers: vec!["steam_api64.dll".into()],
        }),
        detected_dlc_ids: vec!["100".into()],
        architecture: Some("x64".into()),
        engine: Some("Unity".into()),
    }
}

fn suggestions() -> RuleSuggestions {
    RuleSuggestions {
        save_paths: vec![RuleSuggestion::new(
            SavePathRule::file("%APPDATA%/Game", vec![Os::Windows]),
            "Ludusavi manifest: Game",
        )],
        achievement_sources: vec![RuleSuggestion::new(
            AchievementSource {
                path: "%PUBLIC%/Documents/Steam/CODEX/*/achievements.ini".into(),
                format: "codex".into(),
            },
            "found codex.ini in the install folder",
        )],
        config_paths: vec![RuleSuggestion::new(
            ConfigPathRule {
                path: "{InstallDir}/game.ini".into(),
                snapshot: false,
            },
            "config file near Game.exe",
        )],
        warnings: vec!["saveManifest.unavailable".into()],
    }
}

#[test]
fn a_probe_has_exactly_the_documented_keys() {
    let json = check("GameProbe", &probe());
    let steam = &json["steamworks"];
    assert_eq!(steam["features"]["richPresence"], false);
    assert_eq!(steam["featureSource"], "game");
    assert_eq!(json["exeCandidates"][0]["reasons"][0], "name-exact +50");
    assert_eq!(json["suggestedConfigPaths"][0]["rule"]["snapshot"], false);
    assert_eq!(json["suggestionWarnings"][0], "wiki.unavailable");
    check("GameProbe", &GameProbe::default());
}

#[test]
fn rule_suggestions_validate() {
    let json = check("RuleSuggestions", &suggestions());
    assert_eq!(json["achievementSources"][0]["rule"]["format"], "codex");
    check("RuleSuggestions", &RuleSuggestions::default());
}

#[test]
fn targets_and_suggestions_validate() {
    let id = Uuid::new_v4();
    assert_eq!(
        check("ProbeTarget", &ProbeTarget::Game(id))["gameId"],
        id.to_string()
    );
    check("ProbeTarget", &ProbeTarget::Path(PathBuf::from("/games/x")));

    let rule = SavePathRule {
        path: "%APPDATA%/G".into(),
        kind: SavePathKind::File,
        os: vec![Os::Windows],
        ..Default::default()
    };
    let suggestions = SaveSuggestions {
        source: Some(WikiSource {
            page: "Celeste".into(),
            matched_by: MatchedBy::SteamAppId,
        }),
        rules: vec![
            SuggestedRule {
                kind: SuggestedKind::Save,
                os: Os::Windows,
                template: "{{p|appdata}}\\G".into(),
                rule: Some(rule),
                resolved_path: Some("C:/Users/me/AppData/Roaming/G".into()),
                exists: true,
                skipped: None,
                provider: SuggestionProvider::Pcgamingwiki,
            },
            SuggestedRule {
                kind: SuggestedKind::Config,
                os: Os::Linux,
                template: "{{p|steam}}".into(),
                rule: None,
                resolved_path: None,
                exists: false,
                skipped: Some("unsupported variable 'steam'".into()),
                provider: SuggestionProvider::Ludusavi,
            },
        ],
        manifest: Some(ManifestSource {
            title: "Celeste".into(),
            matched_by: MatchedBy::StoreId,
        }),
    };
    check("SaveSuggestions", &suggestions);
    check("SaveSuggestions", &SaveSuggestions::default());
}

#[test]
fn the_schema_rejects_unknown_keys() {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    let wrapper = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$defs": schema["$defs"],
        "$ref": "#/$defs/GameProbe",
    });
    let validator = jsonschema::validator_for(&wrapper).unwrap();
    let mut instance = serde_json::to_value(probe()).unwrap();
    instance["extra"] = json!(1);
    assert!(!validator.is_valid(&instance));
}
