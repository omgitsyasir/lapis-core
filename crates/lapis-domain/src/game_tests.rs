use chrono::{TimeZone, Utc};

use super::*;
use crate::*;

fn full_game() -> GameEntity {
    let mut game = GameEntity::new(CanonicalId::steam(70), "Half-Life");
    let at = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();

    game.state = GameState::Installed;
    game.install_dir = Some("games/half-life".into());
    game.install_size_bytes = Some(5_000_000_000);
    game.tree_hash = Some(format!("tree:blake3:{}", "a".repeat(64)));
    game.version = Some(GameVersion {
        build_id: Some("100".into()),
        branch: Some("beta".into()),
        label: Some("1.1".into()),
        updated_at: Some(at),
        ..Default::default()
    });
    game.available_version = Some(GameVersion::default());
    game.dlc = vec![DlcEntry {
        canonical_id: Some(CanonicalId::steam(71)),
        name: "Extra".into(),
        owned: true,
        released_on: Some(at),
        header: Some(ArtworkImage::new(ArtworkKind::Header)),
        ..Default::default()
    }];
    game.sources = vec![GameSource::new(GameSourceKind::Depot, "steam-tool", "70")];
    game.metadata.developers = vec!["Valve".into()];
    game.metadata.released_on = Some(at);
    game.metadata.protection.drm = vec!["SteamStub".into()];
    game.install_origin = InstallOrigin::Adopted;
    game.artwork.images = vec![ArtworkImage {
        local_path: Some("media/poster.jpg".into()),
        stream_kind: Some(StreamKind::Hls),
        ..ArtworkImage::new(ArtworkKind::Poster)
    }];
    game.artwork.logo_position = Some(LogoPosition {
        pin: LogoPin::BottomLeft,
        width_pct: 40.0,
        height_pct: 25.5,
    });
    game.actions = vec![LaunchAction::primary("Play", "hl.exe")];
    game.scripts.pre_launch = Some(ScriptHook::new("scripts/pre.ps1"));
    game.roms = vec![RomEntry::new("roms/game.bin", "psx")];
    game.save_paths = vec![SavePathRule::file("%APPDATA%/hl", vec![Os::Windows])];
    game.config_profiles = vec![ConfigProfile::new(
        "Deck",
        ConfigTarget::StreamingClient {
            client_id: "deck".into(),
        },
    )];
    game.playtime.record_session("pc", at, 60);
    game.overlay.layers = vec![OverlayLayer {
        provider_key: "lapis-gbe".into(),
        version: Some("1".into()),
        tree_hash: None,
        applied_at: at,
        files: vec![OverlayFileChange {
            relative_path: "steam_api64.dll".into(),
            replaces_original: true,
        }],
    }];
    game.probe = Some(GameProbe {
        exe_candidates: vec![ExeCandidate {
            path: "hl.exe".into(),
            score: 60,
            reasons: vec!["name-exact +50".into()],
            size_bytes: 10,
            ..Default::default()
        }],
        steamworks: Some(SteamworksInfo {
            dll: "steam_api.dll".into(),
            interfaces: vec!["SteamUser023".into()],
            ..Default::default()
        }),
        will_use_emu: true,
        probed_at: Some(at),
        ..Default::default()
    });
    game.suggested_save_paths = vec![RuleSuggestion::new(
        SavePathRule::file("%APPDATA%/hl/cfg", vec![]),
        "store: from the store",
    )];
    game.suggested_config_paths = vec![RuleSuggestion::new(
        ConfigPathRule {
            path: "{InstallDir}/hl.cfg".into(),
            snapshot: false,
        },
        "store: config",
    )];
    game.refresh_capabilities(&CapabilityContext::default());
    game
}

#[test]
fn a_fully_populated_entity_round_trips() {
    let game = full_game();
    let json = serde_json::to_string(&game).unwrap();

    assert!(json.contains("\"canonicalId\":\"steam:70\""));
    assert!(json.contains("\"installSizeBytes\":5000000000"));
    assert!(json.contains("\"suggestedSavePaths\":[{\"rule\""));
    assert!(json.contains("\"suggestedConfigPaths\":[{\"rule\""));
    assert_eq!(serde_json::from_str::<GameEntity>(&json).unwrap(), game);
}

#[test]
fn a_minimal_document_reads_with_defaults() {
    let json =
        r#"{"id":"00000000-0000-0000-0000-000000000001","canonicalId":"local:x","title":"X"}"#;
    let game: GameEntity = serde_json::from_str(json).unwrap();

    assert_eq!(game.state, GameState::Catalog);
    assert!(game.actions.is_empty());
    assert_eq!(game.install_origin, InstallOrigin::Transfer);
    assert_eq!(game.artwork.logo_position, None);
    assert_eq!((game.version, game.available_version), (None, None));
    assert!(game.dlc.is_empty());
    assert_eq!(game.capabilities, GameCapabilities::default());
    assert!(game.suggested_save_paths.is_empty() && game.suggested_config_paths.is_empty());
}

#[test]
fn transitions_clear_the_detail_and_reject_illegal_moves() {
    let mut game = full_game();
    game.state = GameState::Staged;
    game.state_detail = Some("choose an executable".into());

    game.transition_to(GameState::Staged).unwrap();
    assert!(game.state_detail.is_some());

    game.transition_to(GameState::Installed).unwrap();
    assert_eq!(game.state_detail, None);

    game.transition_to(GameState::Running).unwrap();
    assert!(game.transition_to(GameState::Queued).is_err());
    assert_eq!(game.state, GameState::Running);
}

#[test]
fn suspending_is_refused_for_anti_cheat_and_online_only_games() {
    let coop = MultiplayerMode {
        mode: "Online".into(),
        protocol: None,
        min_players: 2,
        max_players: 4,
        spectators: 0,
        description: None,
    };
    let nothing = ProtectionInfo::default();
    let mut game = full_game();
    // Unknown, then single-player, then hybrid.
    game.metadata = GameMetadata::default();
    assert_eq!(game.suspend_refusal(&nothing), None);
    game.metadata.singleplayer = true;
    assert_eq!(game.suspend_refusal(&nothing), None);
    game.metadata.multiplayer_modes = vec![coop];
    assert_eq!(game.suspend_refusal(&nothing), None);
    game.metadata.singleplayer = false;
    assert!(game.suspend_refusal(&nothing).is_some());

    game.metadata = GameMetadata::default();
    let found = ProtectionInfo {
        anti_cheat: vec!["BattlEye".into()],
        ..Default::default()
    };
    assert!(game.suspend_refusal(&found).is_some());
    game.metadata.protection = found;
    assert!(game.suspend_refusal(&nothing).is_some());
}

#[test]
fn old_documents_without_new_fields_still_load() {
    let json = r#"{"id":"00000000-0000-0000-0000-000000000001","canonicalId":"steam:70","title":"T",
        "version":{"buildId":"1"},
        "dlc":[{"name":"D","owned":true,"installed":true}]}"#;
    let game: GameEntity = serde_json::from_str(json).unwrap();

    assert!(game.version_check.is_none());
    let version = game.version.unwrap();
    assert!(version.depots.is_empty() && version.source.is_none());
    assert_eq!(game.dlc[0].active_override, None);
    assert!(!game.dlc[0].active);
    assert!(game.dlc[0].effective_active());
}

#[test]
fn refresh_derives_update_and_dlc_active() {
    let at = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
    let mut game = GameEntity::new(CanonicalId::steam(70), "T");
    game.version_check = Some(VersionCheck {
        latest_build_id: "2".into(),
        branch: None,
        depots: Vec::new(),
        checked_at: at,
        update_available: true,
    });
    game.dlc = vec![
        DlcEntry {
            installed: true,
            ..Default::default()
        },
        DlcEntry {
            installed: true,
            active_override: Some(false),
            ..Default::default()
        },
        DlcEntry {
            installed: false,
            active_override: Some(true),
            ..Default::default()
        },
        DlcEntry::default(),
    ];
    let context = CapabilityContext::default();

    game.refresh_capabilities(&context);
    assert!(!game.version_check.as_ref().unwrap().update_available);
    assert_eq!(
        game.dlc.iter().map(|d| d.active).collect::<Vec<_>>(),
        [true, false, true, false]
    );

    game.version = Some(GameVersion {
        build_id: Some("1".into()),
        ..Default::default()
    });
    game.refresh_capabilities(&context);
    assert!(game.version_check.as_ref().unwrap().update_available);

    game.version = Some(GameVersion {
        build_id: Some("2".into()),
        ..Default::default()
    });
    game.refresh_capabilities(&context);
    assert!(!game.version_check.as_ref().unwrap().update_available);
}

#[test]
fn lineage_entry_without_reason_loads() {
    let json = r#"{"gameId":"00000000-0000-0000-0000-000000000001","provider":"local","saveId":"s",
        "parentSaveId":null,"deviceId":null,"savedAt":"2026-01-01T00:00:00Z",
        "recordedAt":"2026-01-01T00:00:00Z","note":null}"#;
    let entry: SaveLineageEntry = serde_json::from_str(json).unwrap();

    assert_eq!(entry.reason, None);
}
