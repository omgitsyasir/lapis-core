use std::sync::Arc;
use std::sync::atomic::Ordering;

use lapis_domain::{CanonicalId, GameState, TransferState};

use crate::test_sidecar::{FakeSidecars, ID, VERSION, install_depot};
use crate::test_support::{Bed, Builtin, until, wait_until};
use crate::{EngineEvent, LapisEngine};

fn completed(event: &EngineEvent) -> bool {
    matches!(
        event,
        EngineEvent::GameStateChanged {
            state: Some(GameState::Installed),
            ..
        }
    )
}

async fn open(bed: &Bed, builtins: &[Arc<Builtin>], sidecars: &Arc<FakeSidecars>) -> LapisEngine {
    let mut config = bed.config();
    for builtin in builtins {
        config.providers.push(builtin.clone());
    }
    config.sidecar_runner = sidecars.clone();
    LapisEngine::open(config).await.unwrap().0
}

/// Reloads and enables the package, all through the engine.
async fn enable_depot(bed: &Bed, engine: &LapisEngine) {
    install_depot(bed);
    engine.reload().await.unwrap();
    // A package that can run code needs nothing but enabling.
    let overview = engine.extensions().await.unwrap();
    assert!(!overview.extensions[0].enabled && overview.extensions[0].problem.is_none());
    engine.set_enabled(ID, true).await.unwrap();
}

#[tokio::test]
async fn a_completed_transfer_reports_the_job_and_the_game() {
    let bed = Bed::new();
    let engine = open(&bed, &[Builtin::new("built", false)], &Arc::default()).await;
    let mut events = engine.subscribe();

    let queued = engine.enqueue(bed.transfer(1, "built")).await.unwrap();
    assert!(!queued.already_active);
    let seen = until(&mut events, completed).await;

    assert!(seen.iter().any(|e| matches!(
        e,
        EngineEvent::TransferChanged { job }
            if job.id == queued.job.id && job.state == TransferState::Completed
    )));
    let game = engine.games().await.unwrap().remove(0);
    assert_eq!(game.state, GameState::Installed);
    assert!(game.capabilities.can_play);
    let job = engine.job(queued.job.id).await.unwrap().unwrap();
    assert_eq!(job.state, TransferState::Completed);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_job_can_be_paused_resumed_cancelled_and_discarded() {
    let bed = Bed::new();
    let hang = Builtin::new("hang", true);
    let engine = open(&bed, std::slice::from_ref(&hang), &Arc::default()).await;
    let mut events = engine.subscribe();

    let id = engine
        .enqueue(bed.transfer(1, "hang"))
        .await
        .unwrap()
        .job
        .id;
    let again = engine.enqueue(bed.transfer(1, "hang")).await.unwrap();
    assert!(again.already_active);
    assert_eq!(again.job.id, id);

    wait_until(|| hang.calls.load(Ordering::SeqCst) == 1).await;
    assert_eq!(engine.pause(id).await.unwrap().state, TransferState::Paused);
    engine.resume(id).await.unwrap();
    wait_until(|| hang.calls.load(Ordering::SeqCst) == 2).await;
    let cancelled = engine.cancel(id).await.unwrap();
    assert_eq!(cancelled.state, TransferState::Cancelled);
    engine.discard(id).await.unwrap();

    // The record the transfer made goes with it.
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::GameStateChanged { state: None, .. })
    })
    .await;
    assert!(seen.contains(&EngineEvent::TransferRemoved { id }));
    assert!(engine.games().await.unwrap().is_empty());
    assert!(engine.jobs(10).await.unwrap().is_empty());
    let missing = engine.pause(id).await.unwrap_err();
    assert_eq!(missing.code, "transfer.notFound");
    engine.shutdown().await;
}

#[tokio::test]
async fn an_extension_serves_transfers_only_while_it_is_enabled() {
    let bed = Bed::new();
    let sidecars = Arc::new(FakeSidecars::default());
    let engine = open(&bed, &[], &sidecars).await;
    let mut events = engine.subscribe();
    let unknown = engine.enqueue(bed.transfer(1, "depot")).await.unwrap_err();
    assert_eq!(unknown.code, "transfer.unknownProvider");

    enable_depot(&bed, &engine).await;
    let changed = until(&mut events, |e| *e == EngineEvent::ExtensionsChanged).await;
    assert_eq!(changed.len(), 1);
    let registry = engine.registry().await.unwrap();
    assert_eq!(registry.acquisition[0].key, "acquisition:depot");
    let overview = engine.extensions().await.unwrap();
    assert!(overview.extensions[0].enabled);

    engine.enqueue(bed.transfer(1, "depot")).await.unwrap();
    until(&mut events, completed).await;
    assert_eq!(sidecars.spawns.load(Ordering::SeqCst), 1);
    assert_eq!(bed.read("games/1/game.exe"), "MZ");

    engine.set_enabled(ID, false).await.unwrap();
    let refused = engine.enqueue(bed.transfer(2, "depot")).await.unwrap_err();
    assert_eq!(refused.code, "transfer.unknownProvider");
    let games = engine.games().await.unwrap();
    assert!(
        games
            .iter()
            .all(|g| g.canonical_id != CanonicalId::steam(2))
    );

    assert!(engine.registry().await.unwrap().acquisition.is_empty());

    // A listed file that changed fails the integrity check when it is next used.
    let program = bed.path(&format!("data/extensions/{ID}/{VERSION}/bin/tool.exe"));
    std::fs::write(program, b"tampered").unwrap();
    let tampered = engine.set_enabled(ID, true).await.unwrap_err();
    assert_eq!(tampered.code, "extension.integrity");
    assert!(engine.registry().await.unwrap().acquisition.is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_built_in_provider_wins_over_an_extension() {
    let bed = Bed::new();
    let built_in = Builtin::new("depot", false);
    let sidecars = Arc::new(FakeSidecars::default());
    let engine = open(&bed, std::slice::from_ref(&built_in), &sidecars).await;
    enable_depot(&bed, &engine).await;
    let mut events = engine.subscribe();

    engine.enqueue(bed.transfer(1, "depot")).await.unwrap();
    until(&mut events, completed).await;
    assert_eq!(built_in.calls.load(Ordering::SeqCst), 1);
    assert_eq!(sidecars.spawns.load(Ordering::SeqCst), 0);
    engine.shutdown().await;
}

#[tokio::test]
async fn shutdown_kills_an_active_sidecar_and_interrupts_its_job() {
    let bed = Bed::new();
    let sidecars = Arc::new(FakeSidecars {
        hangs: true,
        ..Default::default()
    });
    let engine = open(&bed, &[], &sidecars).await;
    enable_depot(&bed, &engine).await;

    let job = engine.enqueue(bed.transfer(1, "depot")).await.unwrap().job;
    wait_until(|| sidecars.requests.load(Ordering::SeqCst) == 1).await;
    let mut events = engine.subscribe();
    engine.shutdown().await;

    assert!(sidecars.killed.load(Ordering::SeqCst));
    let seen = until(&mut events, |e| *e == EngineEvent::ShutDown).await;
    assert!(seen.iter().any(|e| matches!(
        e,
        EngineEvent::TransferChanged { job } if job.state == TransferState::Interrupted
    )));
    let stored = bed.store().transfer(job.id).unwrap().unwrap();
    assert_eq!(stored.state, TransferState::Interrupted);
}
