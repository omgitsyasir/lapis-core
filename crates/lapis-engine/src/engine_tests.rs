use std::future::{Future, poll_fn};
use std::pin::pin;
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

use chrono::Utc;
use lapis_domain::{CanonicalId, GameEntity, GameSourceKind, GameState, TransferJob, TransferKind};
use lapis_domain::{Runtime, TransferState};
use lapis_saves::{ResolveContext, apply_profile};
use lapis_store::{Enqueued, Store};
use uuid::Uuid;

use super::*;
use crate::test_support::{Bed, Builtin, profile, request, until, wait_until};

/// A `Running` game with its profile swapped in and an open session held by `pid`.
fn running(bed: &Bed, store: &Store, app_id: u64, pid: u32, mark: Option<u64>) -> (Uuid, Uuid) {
    let id = bed.seed(app_id, |game| game.state = GameState::Running);
    let context = ResolveContext {
        env: bed.host(),
        runtime: Runtime::Native,
        install_dir: bed.path(&format!("games/{app_id}")),
        prefix: None,
        users: Default::default(),
    };
    apply_profile(&context, &bed.path("data"), id, &profile()).unwrap();
    let session = store.start_session(id, "pc", Utc::now()).unwrap();
    store.set_session_process(session.id, pid, mark).unwrap();
    (id, session.id)
}

/// Polls `future` exactly once and drops it, like a caller that gives up at once.
async fn give_up_on(future: impl Future) {
    let mut future = pin!(future);
    let pending = poll_fn(|context| Poll::Ready(future.as_mut().poll(context).is_pending()));
    assert!(pending.await);
}

#[tokio::test]
async fn a_second_engine_is_refused_and_the_device_id_is_kept() {
    let bed = Bed::new();
    let (engine, first) = bed.open().await;
    let refused = LapisEngine::open(bed.config()).await.unwrap_err();
    assert_eq!(refused.code, "engine.alreadyRunning");

    engine.shutdown().await;
    let (engine, second) = bed.open().await;
    assert_eq!(second.device_id, first.device_id);
    assert!(Uuid::parse_str(&first.device_id).is_ok());
    assert!(bed.path("data/extensions").is_dir());
    engine.shutdown().await;

    let mut config = bed.config();
    config.device_id = Some("living-room".to_owned());
    let (engine, third) = LapisEngine::open(config).await.unwrap();
    assert_eq!(third.device_id, "living-room");
    engine.shutdown().await;
}

#[tokio::test]
async fn open_recovers_what_an_earlier_engine_left() {
    let bed = Bed::new();
    let store = bed.store();
    let game = GameEntity::new(CanonicalId::steam(1), "Queued");
    let mut job = TransferJob::new(TransferKind::Depot, GameSourceKind::Depot, "T", Utc::now());
    job.canonical_id = Some(game.canonical_id.clone());
    job.destination = bed.path("games/1").to_str().map(str::to_owned);
    let Enqueued::Created(job) = store.enqueue_transfer(&game, job).unwrap() else {
        panic!("nothing else is queued");
    };
    // No process has this PID.
    let (dead, dead_session) = running(&bed, &store, 2, u32::MAX - 1, Some(1));
    let (live, _) = running(&bed, &store, 3, std::process::id(), None);
    drop(store);

    let (engine, report) = bed.open().await;
    assert_eq!(report.transfers.interrupted, [job.id]);
    assert_eq!(report.launches.still_running, [live]);
    assert_eq!(report.launches.released_games, [dead]);
    assert_eq!(report.launches.abandoned_sessions, [dead_session]);
    assert_eq!(report.launches.restored_profiles, [dead]);
    assert!(report.launches.failed.is_empty());
    assert_eq!(bed.read("games/2/video.ini"), "host video");
    assert_eq!(bed.read("games/3/video.ini"), "tv video");
    let state = engine.game(live).await.unwrap().unwrap().state;
    assert_eq!(state, GameState::Running);
    engine.shutdown().await;
}

#[tokio::test]
async fn shutdown_leaves_a_running_game_alone_and_is_the_last_event() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();
    engine.launch(request(id)).await.unwrap();

    let other = engine.clone();
    tokio::join!(engine.shutdown(), other.shutdown());
    engine.shutdown().await;

    assert_eq!(bed.runner.killed(), 0);
    assert!(bed.runner.killed_trees().is_empty());
    let seen = until(&mut events, |e| *e == EngineEvent::ShutDown).await;
    assert!(seen.len() > 1);
    assert!(events.try_recv().is_err());

    for refused in [
        engine.games().await.unwrap_err(),
        engine.game(id).await.unwrap_err(),
        engine.launch(request(id)).await.unwrap_err(),
        engine.stop(id).await.unwrap_err(),
        engine.snapshot_saves(request(id)).await.unwrap_err(),
        engine.save_history(id, 1).await.unwrap_err(),
        engine.enqueue(bed.transfer(1, "x")).await.unwrap_err(),
        engine.jobs(1).await.unwrap_err(),
        engine.job(id).await.unwrap_err(),
        engine.pause(id).await.unwrap_err(),
        engine.resume(id).await.unwrap_err(),
        engine.cancel(id).await.unwrap_err(),
        engine.restore_saves(request(id), "x").await.unwrap_err(),
        engine.emulator_template("x").await.unwrap_err(),
        engine
            .set_emulator_template("x", Default::default())
            .await
            .unwrap_err(),
        engine
            .set_config_profiles(id, Vec::new())
            .await
            .unwrap_err(),
        engine.registry().await.unwrap_err(),
        engine.approve("a", "1").await.unwrap_err(),
        engine.revoke_approval("a", "1").await.unwrap_err(),
        engine.set_enabled("a", true).await.unwrap_err(),
        engine.trust_publisher("k", "n").await.unwrap_err(),
        engine.untrust_publisher("k").await.unwrap_err(),
        engine.discard(id).await.unwrap_err(),
        engine.reload().await.unwrap_err(),
        engine.extensions().await.unwrap_err(),
        engine
            .set_connectivity(Default::default())
            .await
            .unwrap_err(),
    ] {
        assert_eq!(refused.code, "engine.shuttingDown");
    }

    // The lock is free although this engine still exists, and the game is still running.
    let (next, report) = bed.open().await;
    assert_eq!(report.launches.still_running, [id]);
    next.shutdown().await;
}

#[tokio::test]
async fn an_open_nobody_waits_for_finishes_and_shuts_down() {
    let bed = Bed::new();
    let store = bed.store();
    let game = GameEntity::new(CanonicalId::steam(1), "Queued");
    let mut job = TransferJob::new(TransferKind::Depot, GameSourceKind::Depot, "T", Utc::now());
    job.canonical_id = Some(game.canonical_id.clone());
    job.destination = bed.path("games/1").to_str().map(str::to_owned);
    store.enqueue_transfer(&game, job).unwrap();
    // Still running, so opening starts a watcher that only a shutdown ends.
    running(&bed, &store, 2, std::process::id(), None);
    drop(store);

    give_up_on(LapisEngine::open(bed.config())).await;

    // Nothing of the engine is left holding the process runner.
    wait_until(|| Arc::strong_count(&bed.runner) == 1).await;
    let jobs = bed.store().transfers(None, 10).unwrap();
    assert_eq!(jobs[0].state, TransferState::Interrupted);
    assert!(lapis_store::EngineLock::acquire(bed.path("data")).is_ok());
}

#[tokio::test]
async fn a_dropped_caller_neither_half_does_an_operation_nor_stops_shutdown() {
    let bed = Bed::new();
    let (engine, _) = {
        let mut config = bed.config();
        config.providers = vec![Builtin::new("hang", true)];
        LapisEngine::open(config).await.unwrap()
    };
    give_up_on(engine.enqueue(bed.transfer(1, "hang"))).await;
    let mut jobs = Vec::new();
    for _ in 0..1000 {
        jobs = engine.jobs(10).await.unwrap();
        if !jobs.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(jobs.len(), 1);

    give_up_on(engine.shutdown()).await;
    let data = bed.path("data");
    wait_until(|| lapis_store::EngineLock::acquire(&data).is_ok()).await;
    let jobs = bed.store().transfers(None, 10).unwrap();
    assert_eq!(jobs[0].state, TransferState::Interrupted);
}
