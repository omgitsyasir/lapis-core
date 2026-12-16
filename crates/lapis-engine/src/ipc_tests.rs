use std::time::Duration;

use lapis_domain::{
    DiagnosticFilter, GameState, SavePathRule, StoreIdentity, UninstallOptions, store_identity_key,
};
use lapis_launch::game_identity_key;
use serde_json::json;
use tokio::time::{sleep, timeout};

use super::*;
use crate::diagnostics::entry;
use crate::test_ipc::{Client, Locked, Rig, Told};
use crate::test_poll::{eventually, has_code, saved};
use crate::test_support::{request, until};
use crate::{AchievementReport, DiagnosticLevel, DiagnosticSource, EngineEvent};

fn steam(extra: serde_json::Value) -> serde_json::Value {
    let mut params = json!({"platform": "steam"});
    let extra = extra.as_object().cloned().unwrap_or_default();
    params.as_object_mut().unwrap().extend(extra);
    params
}

async fn state(engine: &LapisEngine, game: Uuid) -> GameState {
    engine.game(game).await.unwrap().unwrap().state
}

async fn codes(engine: &LapisEngine) -> Vec<String> {
    let logged = engine.diagnostics(DiagnosticFilter::default()).await;
    logged.unwrap().into_iter().map(|d| d.code).collect()
}

/// Whether the run of `game` has a flush waiting or under way.
fn flushing(engine: &LapisEngine, game: Uuid) -> bool {
    let ipc = engine.inner().ipc.lock().unwrap();
    let runs = ipc.as_ref().map(|ipc| ipc.runs.games());
    runs.is_some_and(|games| games.get(&game).is_some_and(|run| run.flush_task.is_some()))
}

async fn refused(run: &Told) {
    let mut client = Client::connect(&run.endpoint).await;
    client.send("hello", json!({"token": run.token})).await;
    assert_eq!(client.rest().await, b"");
}

#[tokio::test]
async fn a_running_game_reaches_the_engine_and_hears_back() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let mut events = engine.subscribe();
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;

    let report = steam(json!({"apiName": "A", "unlockedAt": "2999-01-01T00:00:00Z"}));
    let answer = client.call("achievementUnlocked", report).await;
    assert_eq!(answer["result"]["firstUnlock"], true, "{answer}");
    let unlocked = answer["result"]["unlockedAt"].as_str().unwrap();
    assert!(unlocked < "2999", "a future time is taken as now");
    let told = client.told("achievementUnlocked").await;
    assert_eq!(told["params"]["apiName"], "A");
    let by_host = AchievementReport {
        api_name: "B".into(),
        ..Default::default()
    };
    engine.unlock_achievement(game, by_host).await.unwrap();
    let told = client.told("achievementUnlocked").await;
    assert_eq!(told["params"]["apiName"], "B");

    for status in ["one", "two", "three"] {
        let presence = steam(json!({"status": status}));
        assert!(client.call("richPresence", presence).await["result"].is_object());
    }
    let presence = |e: &EngineEvent| matches!(e, EngineEvent::RichPresence { .. });
    let first = until(&mut events, presence).await.pop();
    let started = std::time::Instant::now();
    let newest = until(&mut events, presence).await.pop();
    assert!(started.elapsed() > Duration::from_millis(500));
    for (event, wanted) in [(first, "one"), (newest, "three")] {
        let Some(EngineEvent::RichPresence { status, .. }) = event else {
            panic!("{event:?}");
        };
        assert_eq!(status.as_deref(), Some(wanted));
    }

    rig.bed.put("games/70/save/slot", "during");
    let answer = client.call("saveFlush", steam(json!({}))).await;
    assert_eq!(answer["result"]["scheduled"], true);
    let changed = |e: &EngineEvent| matches!(e, EngineEvent::GameChanged { .. });
    until(&mut events, changed).await;
    let saves = rig.saves(&engine, game).await;
    assert_eq!(saves.len(), 2);
    assert_eq!(saves[1].note.as_deref(), Some("mid-run"));

    let answer = client.call("suspendRequest", steam(json!({}))).await;
    assert!(answer["result"].is_object(), "{answer}");
    assert_eq!(state(&engine, game).await, GameState::Suspended);
    client.told("suspended").await;
    engine.resume_game(game).await.unwrap();
    client.told("resumed").await;

    assert!(!format!("{engine:?}").contains(&run.token));
    let logged = engine.diagnostics(DiagnosticFilter::default()).await;
    assert!(!format!("{logged:?}").contains(&run.token));
    while let Ok(event) = events.try_recv() {
        assert!(!format!("{event:?}").contains(&run.token));
    }
    rig.exit(70);
    assert!(client.rest().await.len() < 4096);
    engine.shutdown().await;
}

#[tokio::test]
async fn each_connection_speaks_for_its_own_run_until_it_ends() {
    let rig = Rig::new();
    let (first, second) = (rig.bed.game(70), rig.bed.game(80));
    let engine = rig.open().await;
    let run = rig.launch(&engine, first).await;
    let other = rig.launch(&engine, second).await;
    let mut client = Client::hello(&run).await;
    let mut neighbour = Client::hello(&other).await;

    // Naming another game changes nothing.
    let report = steam(json!({"apiName": "A", "gameId": second}));
    client.call("achievementUnlocked", report).await;
    assert!(engine.achievements(second).await.unwrap().is_empty());
    client
        .call("suspendRequest", steam(json!({"gameId": second})))
        .await;
    assert_eq!(state(&engine, second).await, GameState::Running);
    engine.resume_game(first).await.unwrap();
    client.told("resumed").await;

    rig.exit(70);
    client.rest().await;
    refused(&run).await;
    let report = steam(json!({"apiName": "N"}));
    let answer = neighbour.call("achievementUnlocked", report).await;
    assert_eq!(answer["result"]["firstUnlock"], true);

    // The clean-up after the exit runs on the launcher's task, once the pipe has closed.
    eventually("the first run to end", || async {
        state(&engine, first).await == GameState::Installed
    })
    .await;
    let again = rig.launch(&engine, first).await;
    assert_ne!(again.token, run.token);
    refused(&run).await;
    Client::hello(&again).await;
    engine.shutdown().await;
}

#[tokio::test]
async fn a_restarted_engine_takes_the_same_run_back() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;
    engine.shutdown().await;
    assert!(client.rest().await.is_empty());

    let engine = rig.open().await;
    let mut client = Client::hello(&run).await;
    engine.forget_run(game).await.unwrap();
    client.rest().await;
    refused(&run).await;
    engine.shutdown().await;
}

#[tokio::test]
async fn a_game_that_never_reads_delays_nothing() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut deaf = Client::hello(&run).await;

    let busy = async {
        for n in 0..1500 {
            let report = AchievementReport {
                api_name: format!("{n:0>200}"),
                ..Default::default()
            };
            engine.unlock_achievement(game, report).await.unwrap();
        }
        engine.shutdown().await;
    };
    timeout(Duration::from_secs(120), busy).await.unwrap();
    assert!(deaf.rest().await.len() < 1500 * 200);
}

#[tokio::test]
async fn flushes_are_coalesced_capped_and_retried() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;

    for n in 0..5 {
        rig.bed.put("games/70/save/slot", &format!("burst {n}"));
        client.call("saveFlush", steam(json!({}))).await;
    }
    eventually("the burst's two saves", || saved(&rig, &engine, game, 2)).await;
    sleep(Duration::from_millis(300)).await;
    assert_eq!(rig.saves(&engine, game).await.len(), 2);

    // Asking all the time doesn't put it off for good.
    rig.bed.put("games/70/save/slot", "busy");
    for _ in 0..30 {
        client.call("saveFlush", steam(json!({}))).await;
        sleep(Duration::from_millis(40)).await;
    }
    eventually("a third save", || saved(&rig, &engine, game, 3)).await;
    sleep(Duration::from_millis(300)).await;

    rig.bed.put("games/70/save/slot", "locked for a while");
    let locked = Locked::new(rig.bed.path("games/70/save/slot"));
    client.call("saveFlush", steam(json!({}))).await;
    sleep(Duration::from_millis(500)).await;
    assert_eq!(rig.saves(&engine, game).await.len(), 3);
    drop(locked);
    eventually("the retried save", || saved(&rig, &engine, game, 4)).await;
    assert!(!has_code(&engine, "ipc.flushFailed").await);

    let locked = Locked::new(rig.bed.path("games/70/save/slot"));
    client.call("saveFlush", steam(json!({}))).await;
    eventually("the flush to fail", || has_code(&engine, "ipc.flushFailed")).await;
    drop(locked);
    rig.exit(70);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_flush_that_is_skipped_is_noted_once() {
    let rig = Rig::new();
    let game = rig.bed.seed(70, |g| {
        let config = SavePathRule::file("{InstallDir}/video.ini", vec![]);
        g.save_paths.push(config);
    });
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;

    for _ in 0..2 {
        client.call("saveFlush", steam(json!({}))).await;
        eventually("the flush to end", || async { !flushing(&engine, game) }).await;
    }
    let noted = codes(&engine).await;
    let noted = noted.iter().filter(|c| *c == "ipc.flushSkipped");
    assert_eq!(noted.count(), 1);
    assert_eq!(rig.saves(&engine, game).await.len(), 1);
    engine.shutdown().await;
}

#[tokio::test]
async fn what_a_game_says_about_the_player_stays_its_own() {
    let rig = Rig::new();
    let rule = || SavePathRule::file("{InstallDir}/profiles/{StoreUserId}", vec![]);
    let game = rig.bed.seed(70, |g| g.save_paths = vec![rule()]);
    let other = rig.bed.seed(80, |g| g.save_paths = vec![rule()]);
    for app in [70, 80] {
        rig.bed
            .put(&format!("games/{app}/profiles/player-1234/slot"), "s");
    }
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;

    let bad = steam(json!({"userId": "../up"}));
    let answer = client.call("userIdentity", bad).await;
    assert_eq!(answer["error"]["code"], -32602);
    let elsewhere = json!({"platform": "gog", "userId": "player-1234"});
    let answer = client.call("userIdentity", elsewhere).await;
    assert_eq!(answer["error"]["data"]["code"], "ipc.platformUnknown");
    let who = steam(json!({"userId": "player-1234"}));
    assert!(client.call("userIdentity", who).await["result"].is_object());

    let inner = engine.inner();
    let host: Option<StoreIdentity> = inner.store.setting(&store_identity_key("steam")).unwrap();
    assert_eq!(host, None);
    rig.exit(70);
    client.rest().await;
    let saved = engine.snapshot_saves(request(game)).await.unwrap();
    assert!(saved.fingerprint.is_some());
    let theirs = engine.snapshot_saves(request(other)).await.unwrap();
    assert_eq!(theirs.fingerprint, None);
    // The host's own identity wins over what the game said.
    let mine = StoreIdentity {
        platform: "steam".into(),
        user_id: "host-5678".into(),
        ..Default::default()
    };
    engine.set_store_identity(mine).await.unwrap();
    let saved = engine.snapshot_saves(request(game)).await.unwrap();
    assert_eq!(saved.fingerprint, None);

    let level = DiagnosticLevel::Warning;
    let said = entry(level, DiagnosticSource::Engine, "t", "player-1234", None);
    inner.log.record(vec![said]).await;
    let logged = engine.diagnostics(DiagnosticFilter::default()).await;
    assert!(!format!("{logged:?}").contains("player-1234"));

    let key = game_identity_key("steam", game);
    let held = || inner.store.setting::<StoreIdentity>(&key).unwrap();
    assert!(held().is_some());
    engine.clear_store_identity("Steam").await.unwrap();
    assert_eq!(held(), None);

    inner
        .store
        .set_setting(&key, &StoreIdentity::default())
        .unwrap();
    let options = UninstallOptions {
        remove_record: true,
        ..Default::default()
    };
    engine.uninstall_game(game, options).await.unwrap();
    assert_eq!(held(), None);
    engine.shutdown().await;
}

#[tokio::test]
async fn an_engine_without_an_endpoint_still_opens_and_tells_games_nothing() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let name = Uuid::new_v4().simple().to_string();
    rig.bed
        .store()
        .set_setting(&lapis_domain::ipc_endpoint_key(), &name)
        .unwrap();
    let _taken = lapis_rpc::bind(&name).await.unwrap();

    let engine = rig.open().await;
    assert!(codes(&engine).await.contains(&"ipc.unavailable".to_owned()));
    engine.launch(request(game)).await.unwrap();
    rig.exit(70);
    engine.shutdown().await;

    let mut config = rig.config();
    config.ipc = false;
    let (engine, _) = LapisEngine::open(config).await.unwrap();
    engine.launch(request(game)).await.unwrap();
    engine.shutdown().await;

    for spec in rig.runner.specs() {
        assert!(!spec.env.keys().any(|k| k.starts_with("LAPIS_IPC")));
    }
}
