//! The shapes a client sees, and that the engine can cross threads.

use lapis_domain::{CoreError, GameState};
use serde_json::{json, to_value};
use uuid::Uuid;

use super::*;
use crate::test_support::{Bed, request};
use crate::{
    ArtworkRequest, ConflictReason, EngineEvent, ExitSummary, LapisEngine, LaunchRequestDto,
    LocalGameDto, SaveChange, SnapshotResult, TransferRequestDto,
};

#[test]
fn errors_carry_a_code_a_message_and_any_notices() {
    let error = EngineError::from(StoreError::AlreadyRunning(Uuid::nil()));
    assert_eq!(
        to_value(&error).unwrap(),
        json!({
            "code": "game.running",
            "message": "game 00000000-0000-0000-0000-000000000000 is already running",
        })
    );

    let failure = LaunchFailure {
        error: LaunchError::NotInstalled(Uuid::nil()),
        notices: vec![LaunchNotice::ChangedOutside],
    };
    let value = to_value(EngineError::from(failure)).unwrap();
    assert_eq!(value["code"], "game.notInstalled");
    assert_eq!(value["notices"], json!([{ "type": "changedOutside" }]));

    let refused = LaunchError::SuspendUnsupported {
        game_id: Uuid::nil(),
        reason: "it is multiplayer only".into(),
    };
    assert_eq!(EngineError::from(refused).code, "game.suspendUnsupported");
    let failed = LaunchError::SuspendFailed {
        game_id: Uuid::nil(),
        reason: "x".into(),
    };
    assert_eq!(EngineError::from(failed).code, "game.suspendFailed");
    let frozen = CoreError::InvalidStateTransition {
        from: GameState::Suspended,
        to: GameState::Queued,
    };
    assert_eq!(
        EngineError::from(StoreError::Domain(frozen)).code,
        "game.running"
    );

    let code = |error: ManagerError| EngineError::from(error).code;
    assert_eq!(code(ManagerError::ShuttingDown), "engine.shuttingDown");
    let overlays = [
        (FsError::NeedsConfirmation, "overlay.needsConfirmation"),
        (FsError::DuplicatePath("a".into()), "overlay.pathConflict"),
        (FsError::BackupInvalid("a".into()), "overlay.blocked"),
        (
            FsError::StripIncomplete { paths: Vec::new() },
            "overlay.stripIncomplete",
        ),
        (FsError::InvalidProvider("a".into()), "internal"),
    ];
    for (error, code) in overlays {
        assert_eq!(EngineError::from(LaunchError::Fs(error)).code, code);
    }
    let refused = LaunchError::Overlay {
        extension_id: "emu".into(),
        code: "extension.disabled",
        message: "off".into(),
    };
    assert_eq!(EngineError::from(refused).code, "extension.disabled");

    let releases = [
        (ExtensionError::InvalidRepo, "invalidRepo"),
        (ExtensionError::InvalidToken, "unauthorized"),
        (ExtensionError::ReleaseNotFound, "releaseNotFound"),
        (ExtensionError::AssetNotFound("a".into()), "assetNotFound"),
        (ExtensionError::AssetAmbiguous("a".into()), "assetAmbiguous"),
        (ExtensionError::RateLimited, "rateLimited"),
        (ExtensionError::DownloadFailed("a".into()), "downloadFailed"),
        (ExtensionError::BadArchive("a".into()), "badArchive"),
        (ExtensionError::SourceConflict("a".into()), "sourceConflict"),
        (ExtensionError::InUse("a".into()), "inUse"),
        (ExtensionError::NotFromRelease("a".into()), "notFromRelease"),
    ];
    for (error, code) in releases {
        assert_eq!(EngineError::from(error).code, format!("extension.{code}"));
    }

    let other = ExtensionError::Io(std::io::Error::other("disk"));
    assert_eq!(EngineError::from(other).code, "internal");
}

#[test]
fn events_are_tagged_and_camel_case() {
    let id = Uuid::nil();
    let shape = |event| to_value(event).unwrap();
    assert_eq!(
        shape(EngineEvent::GameStateChanged {
            game_id: id,
            state: Some(GameState::Running),
        }),
        json!({ "type": "gameStateChanged", "gameId": id, "state": "Running" })
    );
    assert_eq!(
        shape(EngineEvent::SaveConflict {
            game_id: id,
            reason: ConflictReason::ChangedOutside,
            save_id: None,
        }),
        json!({
            "type": "saveConflict", "gameId": id, "reason": "changedOutside", "saveId": null,
        })
    );
    assert_eq!(
        shape(EngineEvent::GameChanged { game_id: id }),
        json!({ "type": "gameChanged", "gameId": id })
    );
    assert_eq!(
        shape(EngineEvent::GameSuspended { game_id: id }),
        json!({ "type": "gameSuspended", "gameId": id })
    );
    assert_eq!(
        shape(EngineEvent::GameResumed { game_id: id }),
        json!({ "type": "gameResumed", "gameId": id })
    );
    let exited = shape(EngineEvent::GameExited {
        game_id: id,
        summary: ExitSummary::default(),
    });
    assert_eq!(exited["summary"]["playedSeconds"], 0);
    let unlocked_at = chrono::DateTime::UNIX_EPOCH;
    assert_eq!(
        shape(EngineEvent::AchievementUnlocked {
            game_id: id,
            api_name: "A".into(),
            unlocked_at,
        }),
        json!({
            "type": "achievementUnlocked", "gameId": id, "apiName": "A",
            "unlockedAt": "1970-01-01T00:00:00Z",
        })
    );
    assert_eq!(
        shape(EngineEvent::RichPresence {
            game_id: id,
            platform: "steam".into(),
            status: None,
            fields: [("level".to_owned(), "3".to_owned())].into(),
        }),
        json!({
            "type": "richPresence", "gameId": id, "platform": "steam", "status": null,
            "fields": { "level": "3" },
        })
    );
    assert_eq!(shape(EngineEvent::ShutDown), json!({ "type": "shutDown" }));
}

#[test]
fn requests_and_results_are_camel_case() {
    let launch: LaunchRequestDto = serde_json::from_value(json!({
        "gameId": Uuid::nil(),
        "clientId": "tv",
        "compat": { "program": "proton", "prefix": { "prefix": "/p", "userName": "steamuser" } },
    }))
    .unwrap();
    assert_eq!(launch.client_id.as_deref(), Some("tv"));
    assert_eq!(launch.compat.unwrap().prefix.user_name, "steamuser");

    let transfer = json!({
        "canonicalId": "steam:70",
        "title": "Game",
        "source": { "kind": "Depot", "driverKey": "depot", "externalKey": "70" },
        "driverKey": "depot",
        "kind": "Depot",
        "destination": "games/70",
    });
    let dto: TransferRequestDto = serde_json::from_value(transfer).unwrap();
    assert_eq!(to_value(&dto).unwrap()["driverKey"], "depot");

    let snapshot = SnapshotResult {
        fingerprint: None,
        change: SaveChange::NoSaves,
        skipped_links: Vec::new(),
        conflict_copy: None,
    };
    assert_eq!(
        to_value(snapshot).unwrap(),
        json!({ "fingerprint": null, "change": "noSaves", "skippedLinks": [], "conflictCopy": null })
    );
}

#[test]
fn library_requests_are_camel_case_and_library_errors_have_codes() {
    let game: LocalGameDto = serde_json::from_value(json!({
        "title": "Mine",
        "installDir": "games/mine",
        "savePaths": [{ "path": "{InstallDir}/save" }],
    }))
    .unwrap();
    assert_eq!(game.canonical_id, None);
    assert_eq!(game.save_paths.len(), 1);

    let artwork: ArtworkRequest = serde_json::from_value(json!({
        "images": [{ "kind": "Video", "streamUrl": "u", "streamKind": "Dash", "sortOrder": 2 }],
        "logoPosition": { "pin": "BottomLeft", "widthPct": 50.0, "heightPct": 20.0 },
    }))
    .unwrap();
    assert_eq!(artwork.images[0].sort_order, 2);
    assert_eq!(
        to_value(&artwork).unwrap()["images"][0]["thumbSource"],
        json!(null)
    );

    let dlc: crate::DlcInput = serde_json::from_value(json!({
        "name": "Extra", "canonicalId": "steam:71", "sizeBytes": 5,
    }))
    .unwrap();
    assert_eq!((dlc.size_bytes, dlc.owned), (Some(5), false));
    let locked = LaunchError::DlcRequired {
        action: "Play".into(),
        dlc: crate::CanonicalId::steam(71),
    };
    assert_eq!(EngineError::from(locked).code, "launch.dlcRequired");

    let codes = [
        (StoreError::GameExists(Uuid::nil()), "game.exists"),
        (
            StoreError::CanonicalIdInUse {
                canonical_id: "steam:1".into(),
                holder: Uuid::nil(),
            },
            "game.idInUse",
        ),
        (
            StoreError::InstallDirTaken("x".into()),
            "game.installDirTaken",
        ),
        (
            StoreError::InstallAdopted("x".into()),
            "transfer.adoptedInstall",
        ),
    ];
    for (error, code) in codes {
        assert_eq!(EngineError::from(error).code, code);
    }
    let pending = LibraryError::RestorePending(Uuid::nil());
    assert_eq!(EngineError::from(pending).code, "saves.restorePending");
}

#[test]
fn release_options_are_camel_case_and_all_optional() {
    let options: crate::InstallOptions = serde_json::from_value(json!({
        "tagPrefix": "steam-", "assetPattern": "a.zip", "githubToken": "ghp_secret",
    }))
    .unwrap();
    assert_eq!(options.tag, None);
    assert_eq!(options.tag_prefix.as_deref(), Some("steam-"));
    assert_eq!(options.asset_pattern.as_deref(), Some("a.zip"));
    assert!(!format!("{options:?}").contains("secret"));
    let update: crate::UpdateOptions = serde_json::from_value(json!({})).unwrap();
    assert_eq!(update.github_token, None);
}

#[tokio::test]
async fn reports_and_the_registry_serialize() {
    let bed = Bed::new();
    let (engine, report) = bed.open().await;
    let value = to_value(&report).unwrap();
    assert_eq!(value["transfers"]["interrupted"], json!([]));
    assert_eq!(value["launches"]["stillRunning"], json!([]));
    assert_eq!(value["launches"]["resumed"], json!([]));
    assert_eq!(value["launches"]["strippedOverlays"], json!([]));
    assert_eq!(value["launches"]["estimatedSessions"], json!([]));
    assert_eq!(value["runId"], json!(report.run_id));
    assert_eq!(value["extensionErrors"], json!([]));
    let registry = to_value(engine.registry().await.unwrap()).unwrap();
    assert_eq!(
        (&registry["remote"], &registry["service"]),
        (&json!([]), &json!([]))
    );
    for removed in ["manifestSource", "discover", "saveSync", "preset"] {
        assert!(registry.get(removed).is_none(), "{removed}");
    }
    let none = json!({ "installed": [], "updated": [], "failed": [] });
    assert_eq!(value["bundled"], none);
    engine.shutdown().await;
}

fn send_sync<T: Send + Sync + Clone>() {}

fn send<T: Send>(_: T) {}

/// Never run: it only has to compile.
#[allow(dead_code)]
fn futures_are_send(engine: &LapisEngine, transfer: TransferRequestDto, local: LocalGameDto) {
    let id = Uuid::nil();
    send(LapisEngine::open(crate::EngineConfig::new("x")));
    send(engine.shutdown());
    send(engine.games());
    send(engine.game(id));
    send(engine.emulator_template("x"));
    send(engine.set_emulator_template("x", Default::default()));
    send(engine.enqueue(transfer));
    send(engine.add_local_game(local));
    send(engine.fill_metadata(id, Default::default()));
    send(engine.set_metadata(id, Default::default()));
    send(engine.set_actions(id, Vec::new()));
    send(engine.set_save_paths(id, Vec::new()));
    send(engine.set_artwork(id, Default::default()));
    send(engine.set_dlc(id, Vec::new()));
    send(engine.set_achievements(id, Vec::new()));
    send(engine.achievements(id));
    send(engine.unlock_achievement(id, Default::default()));
    send(engine.set_version(id, None));
    send(engine.set_available_version(id, None));
    send(engine.set_config_profiles(id, Vec::new()));
    send(engine.set_connectivity(Default::default()));
    send(engine.pause(id));
    send(engine.resume(id));
    send(engine.cancel(id));
    send(engine.discard(id));
    send(engine.job(id));
    send(engine.jobs(1));
    send(engine.launch(request(id)));
    send(engine.stop(id));
    send(engine.suspend_game(id));
    send(engine.resume_game(id));
    send(engine.snapshot_saves(request(id)));
    send(engine.restore_saves(request(id), "x"));
    send(engine.save_history(id, 1));
    send(engine.reload());
    send(engine.extensions());
    send(engine.registry());
    send(engine.set_enabled("a", true));
    send(engine.install_extension("o/r", Default::default()));
    send(engine.check_extension_updates(Default::default()));
    send(engine.update_extension("a", Default::default()));
}

#[test]
fn the_engine_can_be_shared_between_threads() {
    send_sync::<LapisEngine>();
}
