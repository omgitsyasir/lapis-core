//! The DTOs, serialized, against `protocol/v1/lapis-probe.schema.json`.

use std::path::PathBuf;

use chrono::{TimeZone, Utc};
use lapis_domain::{
    ExeCandidate, FeatureSource, GameProbe, Os, SavePathKind, SavePathRule, SteamFeatures,
    SteamworksInfo,
};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::probe_dto::{
    MatchedBy, ProbeTarget, SaveSuggestions, SuggestedKind, SuggestedRule, WikiSource,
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
    }
}

#[test]
fn a_probe_has_exactly_the_documented_keys() {
    let json = check("GameProbe", &probe());
    let steam = &json["steamworks"];
    assert_eq!(steam["features"]["richPresence"], false);
    assert_eq!(steam["featureSource"], "game");
    assert_eq!(json["exeCandidates"][0]["reasons"][0], "name-exact +50");
    check("GameProbe", &GameProbe::default());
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
            },
            SuggestedRule {
                kind: SuggestedKind::Config,
                os: Os::Linux,
                template: "{{p|steam}}".into(),
                rule: None,
                resolved_path: None,
                exists: false,
                skipped: Some("unsupported variable 'steam'".into()),
            },
        ],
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
