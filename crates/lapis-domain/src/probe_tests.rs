use super::*;

#[test]
fn keys_are_camel_case() {
    let probe = GameProbe {
        exe_candidates: vec![ExeCandidate {
            path: "Game.exe".into(),
            score: 10,
            reasons: vec!["name-exact".into()],
            product_name: Some("Game".into()),
            file_version: Some("1.2.3.4".into()),
            size_bytes: 5,
        }],
        steamworks: Some(SteamworksInfo {
            dll: "steam_api64.dll".into(),
            dll_version: Some("8.60.0.0".into()),
            sdk_version: Some(">=1.53".into()),
            interfaces: vec!["SteamUser023".into()],
            features: SteamFeatures {
                rich_presence: true,
                ..Default::default()
            },
            feature_source: FeatureSource::Dll,
            libraries: vec!["steam_api64.dll".into()],
        }),
        anti_cheat: vec!["BattlEye".into()],
        launchers: vec!["EA app".into()],
        will_use_emu: true,
        probed_at: None,
        ..Default::default()
    };
    let json = serde_json::to_string(&probe).unwrap();
    for key in [
        "exeCandidates",
        "productName",
        "fileVersion",
        "sizeBytes",
        "dllVersion",
        "sdkVersion",
        "featureSource",
        "richPresence",
        "antiCheat",
        "willUseEmu",
        "probedAt",
    ] {
        assert!(json.contains(&format!("\"{key}\"")), "{key} in {json}");
    }
    assert_eq!(serde_json::from_str::<GameProbe>(&json).unwrap(), probe);
}

#[test]
fn partial_documents_read_with_defaults() {
    let probe: GameProbe = serde_json::from_str(r#"{"willUseEmu":true}"#).unwrap();
    assert!(probe.will_use_emu && probe.exe_candidates.is_empty());
}

#[test]
fn a_game_document_without_a_probe_still_loads() {
    let json =
        r#"{"id":"00000000-0000-0000-0000-000000000001","canonicalId":"local:x","title":"X"}"#;
    let game: crate::GameEntity = serde_json::from_str(json).unwrap();
    assert_eq!(game.probe, None);
}

#[test]
fn a_stored_steamworks_without_libraries_reads_as_none() {
    let json = r#"{"dll":"steam_api.dll","interfaces":["SteamUser023"],"featureSource":"dll"}"#;
    let steam: SteamworksInfo = serde_json::from_str(json).unwrap();
    assert!(steam.libraries.is_empty());
    assert_eq!(steam.dll, "steam_api.dll");
}
