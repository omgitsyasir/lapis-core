use std::fs;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use lapis_domain::{ArtworkImage, ArtworkKind, CanonicalId, DlcEntry, GameState, SavePathRule};
use serde_json::json;
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::test_refresh::{
    Describers, FILES, PROVIDER, Script, bare, full_answer, game, open, staged,
};
use crate::test_support::{Bed, wait_until};
use crate::{AchievementInput, AchievementReport, EngineEvent, RefreshOptions};

const REPLACE: RefreshOptions = RefreshOptions {
    replace: true,
    language: None,
};

fn changes(events: &mut broadcast::Receiver<EngineEvent>, id: Uuid) -> usize {
    let mut count = 0;
    while let Ok(event) = events.try_recv() {
        count += usize::from(event == EngineEvent::GameChanged { game_id: id });
    }
    count
}

fn send<T: Send>(value: T) -> T {
    value
}

#[tokio::test]
async fn a_bare_game_takes_everything_the_provider_knows() {
    let bed = Bed::new();
    let id = bed.seed(70, bare);
    let sidecars = Arc::new(Describers::default());
    let engine = open(&bed, &sidecars).await;
    sidecars.answer(full_answer(), FILES);
    assert_eq!(
        engine.registry().await.unwrap().metadata[0].key,
        "metadata:steam"
    );
    let mut events = engine.subscribe();

    let refresh = engine.refresh_metadata(id, RefreshOptions::default());
    let result = send(refresh).await.unwrap();

    assert_eq!(result.provider, PROVIDER);
    assert_eq!(result.skipped, ["savePaths:%APPDATA%"]);
    let found = game(&engine, id).await;
    assert_eq!(found, result.game);
    assert_eq!(found.state, GameState::Installed);
    assert_eq!(found.metadata.description.as_deref(), Some("Theirs"));
    assert_eq!(found.metadata.source.as_deref(), Some(PROVIDER));
    assert!(found.metadata.fetched_on.is_some());
    assert_eq!(found.actions[0].executable, "./game.exe");
    assert_eq!(
        found.save_paths,
        [SavePathRule::file("%APPDATA%/Game", vec![])]
    );
    assert_eq!(found.available_version.unwrap().label.unwrap(), "2.0");
    assert_eq!(found.version, None);

    let cached = |path: &Option<String>| {
        let path = path.as_ref().unwrap();
        assert!(path.starts_with(&id.to_string()), "{path}");
        assert!(engine.media_root().join(path).is_file(), "{path}");
    };
    cached(&found.artwork.first(ArtworkKind::Poster).unwrap().local_path);
    let hero = found.artwork.first(ArtworkKind::Hero).unwrap();
    assert!(hero.remote_url.is_some() && hero.local_path.is_none());
    assert_eq!(found.dlc[0].canonical_id, Some(CanonicalId::steam(71)));
    assert!(!found.dlc[0].owned && !found.dlc[0].installed);
    cached(&found.dlc[0].header.as_ref().unwrap().local_path);
    let achievements = engine.achievements(id).await.unwrap();
    cached(&achievements[0].definition.icon.as_ref().unwrap().local_path);
    assert!(!staged(&bed, id));

    let params = sidecars.requests.lock().unwrap()[0].clone();
    assert_eq!(params["canonicalId"], "steam:70");
    assert_eq!(params["language"], "en");
    engine.shutdown().await;
    assert_eq!(changes(&mut events, id), 1);
}

#[tokio::test]
async fn the_games_own_values_stay_unless_replaced() {
    let bed = Bed::new();
    let id = bed.seed(70, |game| {
        game.metadata.description = Some("Mine".into());
        game.metadata.notes = Some("My note".into());
        game.artwork.images = vec![ArtworkImage {
            remote_url: Some("https://example.invalid/mine.jpg".into()),
            ..ArtworkImage::new(ArtworkKind::Hero)
        }];
        game.dlc = vec![DlcEntry {
            name: "More".into(),
            owned: true,
            installed: true,
            ..Default::default()
        }];
    });
    let sidecars = Arc::new(Describers::default());
    let engine = open(&bed, &sidecars).await;
    let mine = AchievementInput {
        api_name: "A".into(),
        name: "Mine".into(),
        ..Default::default()
    };
    engine.set_achievements(id, vec![mine]).await.unwrap();
    let report = AchievementReport {
        api_name: "A".into(),
        ..Default::default()
    };
    engine.unlock_achievement(id, report).await.unwrap();
    let before = game(&engine, id).await;
    sidecars.answer(full_answer(), FILES);

    let kept = engine.refresh_metadata(id, RefreshOptions::default()).await;
    let kept = kept.unwrap().game;
    assert_eq!(kept.metadata.description.as_deref(), Some("Mine"));
    assert_eq!(kept.actions, before.actions);
    assert_eq!(kept.save_paths, before.save_paths);
    // Artwork is provider data, so a plain refresh updates it even without `replace`.
    let hero = kept.artwork.first(ArtworkKind::Hero).unwrap();
    assert!(hero.remote_url.as_ref().unwrap().ends_with("hero.jpg"));
    assert!(kept.artwork.first(ArtworkKind::Poster).is_some());
    assert_eq!(
        engine.achievements(id).await.unwrap()[0].definition.name,
        "Mine"
    );

    let replaced = engine.refresh_metadata(id, REPLACE).await.unwrap().game;
    assert_eq!(replaced.metadata.description.as_deref(), Some("Theirs"));
    assert_eq!(replaced.metadata.notes.as_deref(), Some("My note"));
    assert_eq!(replaced.actions[0].executable, "./game.exe");
    assert_eq!(
        replaced.save_paths,
        [SavePathRule::file("%APPDATA%/Game", vec![])]
    );
    let hero = replaced.artwork.first(ArtworkKind::Hero).unwrap();
    assert!(hero.remote_url.as_ref().unwrap().ends_with("hero.jpg"));
    assert!(replaced.dlc[0].owned && replaced.dlc[0].installed);
    let achievement = &engine.achievements(id).await.unwrap()[0];
    assert_eq!(achievement.definition.name, "First");
    assert!(achievement.progress.unlocked_at.is_some());
    engine.shutdown().await;
}

#[tokio::test]
async fn launch_details_are_left_for_the_download_of_an_absent_game() {
    let bed = Bed::new();
    let id = bed.seed(70, |game| {
        bare(game);
        game.install_dir = None;
        game.state = GameState::default();
        game.state_detail = None;
    });
    let sidecars = Arc::new(Describers::default());
    let engine = open(&bed, &sidecars).await;
    sidecars.answer(
        json!({
            "actions": [{"name": "Play", "executable": "a.exe"}],
            "savePaths": [{"path": "saves"}],
        }),
        &[],
    );
    let result = engine.refresh_metadata(id, REPLACE).await.unwrap();
    assert_eq!(result.skipped, ["actions", "savePaths"]);
    assert!(result.game.actions.is_empty() && result.game.save_paths.is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn save_paths_wait_for_an_unfinished_restore() {
    let bed = Bed::new();
    let id = bed.seed(70, |_| {});
    let sidecars = Arc::new(Describers::default());
    let engine = open(&bed, &sidecars).await;
    bed.put(&format!("data/save-snapshots/{id}/restore.json"), "{}");
    sidecars.answer(json!({"savePaths": [{"path": "other"}]}), &[]);
    let result = engine.refresh_metadata(id, REPLACE).await.unwrap();
    assert_eq!(result.skipped, ["savePaths"]);
    assert_eq!(result.game.save_paths[0].path, "{InstallDir}/save");
    engine.shutdown().await;
}

#[tokio::test]
async fn a_refresh_can_be_cancelled_and_runs_once_per_game() {
    let bed = Bed::new();
    let id = bed.seed(70, bare);
    let sidecars = Arc::new(Describers::default());
    let engine = open(&bed, &sidecars).await;
    let before = game(&engine, id).await;
    assert!(!engine.cancel_metadata_refresh(id).await.unwrap());

    for (round, answers_cancel) in [false, true].into_iter().enumerate() {
        sidecars.set(Script {
            result: full_answer(),
            files: FILES.to_vec(),
            hangs: true,
            answers_cancel,
            ..Script::default()
        });
        sidecars.killed.store(false, Ordering::SeqCst);
        let other = engine.clone();
        let running = tokio::spawn(async move { other.refresh_metadata(id, REPLACE).await });
        wait_until(|| sidecars.asked() > round).await;

        let busy = engine.refresh_metadata(id, REPLACE).await.unwrap_err();
        assert_eq!(busy.code, "metadata.busy");
        assert!(engine.cancel_metadata_refresh(id).await.unwrap());
        let cancelled = running.await.unwrap().unwrap_err();
        assert_eq!(cancelled.code, "metadata.cancelled");
        assert!(sidecars.killed.load(Ordering::SeqCst));
        assert_eq!(game(&engine, id).await, before);
        assert!(!staged(&bed, id));
    }
    assert_eq!(sidecars.spawns.load(Ordering::SeqCst), 2);
    engine.shutdown().await;
}

#[tokio::test]
async fn shutdown_does_not_wait_for_a_hung_provider() {
    let bed = Bed::new();
    let id = bed.seed(70, bare);
    let sidecars = Arc::new(Describers::default());
    let engine = open(&bed, &sidecars).await;
    sidecars.set(Script {
        hangs: true,
        ..Script::default()
    });
    let other = engine.clone();
    let running = tokio::spawn(async move { other.refresh_metadata(id, REPLACE).await });
    wait_until(|| sidecars.asked() == 1).await;

    let limit = std::time::Duration::from_secs(20);
    tokio::time::timeout(limit, engine.shutdown())
        .await
        .unwrap();
    let cancelled = running.await.unwrap().unwrap_err();
    assert_eq!(cancelled.code, "metadata.cancelled");
    assert!(sidecars.killed.load(Ordering::SeqCst));
}

#[tokio::test]
async fn what_stops_a_refresh_has_its_own_code() {
    let bed = Bed::new();
    let id = bed.seed(70, |_| {});
    let local = bed.seed(71, |game| {
        game.canonical_id = CanonicalId::parse("local:mine").unwrap();
    });
    bed.put("data/metadata-staging/left/over", "from a crash");
    let sidecars = Arc::new(Describers::default());
    let engine = open(&bed, &sidecars).await;
    assert!(!bed.path("data/metadata-staging").exists());
    let before = game(&engine, id).await;
    let code = async |id| {
        let refused = engine.refresh_metadata(id, RefreshOptions::default()).await;
        refused.unwrap_err().code
    };

    assert_eq!(code(local).await, "metadata.noProvider");
    assert_eq!(code(Uuid::new_v4()).await, "game.notFound");
    assert_eq!(sidecars.spawns.load(Ordering::SeqCst), 0);

    sidecars.set(Script {
        result: json!({"code": 1, "message": "nothing", "data": {"code": "atlas.unknown"}}),
        fails: true,
        ..Script::default()
    });
    let failed = engine.refresh_metadata(id, RefreshOptions::default()).await;
    let failed = failed.unwrap_err();
    assert_eq!(failed.code, "metadata.failed");
    assert_eq!(failed.message, "atlas.unknown: nothing");

    fs::write(
        bed.path("data/extensions/Atlas/1.0.0/bin/tool.exe"),
        "changed",
    )
    .unwrap();
    assert_eq!(code(id).await, "extension.notUsable");

    engine.set_enabled(PROVIDER, false).await.unwrap();
    assert_eq!(code(id).await, "metadata.noProvider");
    assert_eq!(game(&engine, id).await, before);
    engine.shutdown().await;
}
