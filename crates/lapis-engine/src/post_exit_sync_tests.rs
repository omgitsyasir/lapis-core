use std::time::Duration;

use crate::EngineEvent;
use crate::sync_dto::SyncEventState;
use crate::test_support::{Bed, request, until, wait_until};
use crate::test_sync::Pair;

#[tokio::test]
async fn the_exit_waits_for_the_saves_to_sync() {
    let pair = Pair::new(true).await;
    let mut events = pair.a.subscribe();
    pair.a.launch(request(Pair::GAME)).await.unwrap();
    assert_eq!(pair.hub.state().ops.len(), 0);
    pair.a_bed.runner.exit(0);
    let seen = until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;
    // The pass for that game ran, and ended, before the game was reported as exited.
    let synced = seen.iter().position(|e| {
        matches!(e, EngineEvent::SyncStateChanged { state: SyncEventState::Synced, game_ids: Some(games), .. }
            if games == &[Pair::GAME])
    });
    assert!(synced.is_some(), "{seen:?}");
    assert!(!pair.hub.state().ops.is_empty());
    pair.shutdown().await;
}

#[tokio::test]
async fn without_an_instance_the_exit_does_not_wait() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();
    engine.launch(request(id)).await.unwrap();
    bed.runner.exit(0);
    let seen = until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, EngineEvent::SyncStateChanged { .. }))
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn a_running_game_follows_the_other_device_once_it_has_exited() {
    let pair = Pair::new(true).await;
    pair.a.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.b.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.settle().await;
    let mut events = pair.b.subscribe();
    pair.b.launch(request(Pair::GAME)).await.unwrap();

    pair.a_bed.put("games/70/save/slot", "after");
    pair.a.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.a.sync_now(None).await.unwrap();
    pair.b.sync_now(None).await.unwrap();
    // Not while the game has the files.
    assert_eq!(pair.b_bed.read("games/70/save/slot"), "before");

    pair.b_bed.runner.exit(0);
    until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;
    wait_until(|| pair.b_bed.read("games/70/save/slot") == "after").await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    pair.shutdown().await;
}
