use lapis_domain::GameSyncKind;

use crate::test_support::{Bed, request, until};
use crate::test_sync::{FakeHub, FakeTransport, Pair};
use crate::{EngineEvent, GameMetadata};

async fn state(engine: &crate::LapisEngine) -> (GameSyncKind, u32, bool) {
    let game = engine.game(Pair::GAME).await.unwrap().unwrap();
    (
        game.sync.state,
        game.sync.pending_ops,
        game.sync.last_synced_at.is_some(),
    )
}

#[tokio::test]
async fn without_a_transport_a_game_is_not_synced() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let game = engine.game(id).await.unwrap().unwrap();
    assert_eq!(game.sync.state, GameSyncKind::NotSynced);
    let all = engine.games().await.unwrap();
    assert!(all.iter().all(|g| g.sync.state == GameSyncKind::NotSynced));
    engine.shutdown().await;
}

#[tokio::test]
async fn ops_wait_as_pending_until_a_pass_pushes_them() {
    let pair = Pair::new(true).await;
    let (kind, pending, synced_at) = state(&pair.a).await;
    assert_eq!(kind, GameSyncKind::Pending);
    assert!(pending > 0 && !synced_at);

    pair.settle().await;
    let (kind, pending, synced_at) = state(&pair.a).await;
    assert_eq!((kind, pending, synced_at), (GameSyncKind::Synced, 0, true));
    assert_eq!(state(&pair.b).await.0, GameSyncKind::Synced);

    let mut events = pair.a.subscribe();
    let metadata = GameMetadata {
        description: Some("changed".to_owned()),
        ..Default::default()
    };
    pair.a.set_metadata(Pair::GAME, metadata).await.unwrap();
    assert_eq!(state(&pair.a).await.0, GameSyncKind::Pending);
    pair.a.sync_now(None).await.unwrap();
    assert_eq!(state(&pair.a).await.0, GameSyncKind::Synced);
    // The game is announced as it changed, and again when the pass settled it.
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::SyncStateChanged { state, .. } if *state == crate::SyncEventState::Synced)
    })
    .await;
    let changed = seen
        .iter()
        .filter(|e| matches!(e, EngineEvent::GameChanged { game_id } if *game_id == Pair::GAME))
        .count();
    assert!(changed >= 1, "{seen:?}");
    pair.shutdown().await;
}

#[tokio::test]
async fn the_state_is_read_from_the_op_log_again_after_a_reopen() {
    let pair = Pair::new(true).await;
    pair.settle().await;
    pair.a.set_version(Pair::GAME, None).await.unwrap();
    let metadata = GameMetadata {
        description: Some("offline edit".to_owned()),
        ..Default::default()
    };
    pair.a.set_metadata(Pair::GAME, metadata).await.unwrap();
    pair.a.shutdown().await;
    let (reopened, _) = pair.a_bed.open().await;
    assert_eq!(state(&reopened).await.0, GameSyncKind::NotSynced);
    let hub = std::sync::Arc::new(FakeHub::default());
    reopened
        .inner()
        .sync
        .register(FakeTransport::new("hub", &hub));
    let (kind, pending, _) = state(&reopened).await;
    assert_eq!(kind, GameSyncKind::Pending);
    assert!(pending > 0);
    reopened.shutdown().await;
    pair.b.shutdown().await;
}

#[tokio::test]
async fn a_save_conflict_shows_on_the_game() {
    let pair = Pair::new(true).await;
    pair.a.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.b.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.settle().await;
    pair.a_bed.put("games/70/save/slot", "from A");
    pair.a.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.b_bed.put("games/70/save/slot", "from B");
    pair.settle().await;
    assert_eq!(state(&pair.a).await.0, GameSyncKind::Conflict);
    assert_eq!(state(&pair.b).await.0, GameSyncKind::Conflict);
    pair.shutdown().await;
}

#[tokio::test]
async fn playtime_days_can_be_narrowed_to_one_device() {
    let pair = Pair::new(true).await;
    let mut events = pair.a.subscribe();
    pair.a.launch(request(Pair::GAME)).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    pair.a_bed.runner.exit(0);
    until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;
    pair.settle().await;
    let from = chrono::Utc::now() - chrono::TimeDelta::days(1);
    let to = from + chrono::TimeDelta::days(2);
    let total = |days: Vec<lapis_domain::PlaytimeDay>| days.iter().map(|d| d.seconds).sum::<u64>();
    let all = pair.b.playtime_days(from, to, 0, None).await.unwrap();
    let from_a = pair
        .b
        .playtime_days(from, to, 0, Some(&pair.a_id))
        .await
        .unwrap();
    let from_b = pair
        .b
        .playtime_days(from, to, 0, Some(&pair.b_id))
        .await
        .unwrap();
    assert!(total(all) >= 1);
    assert!(total(from_a) >= 1);
    assert_eq!(total(from_b), 0);
    pair.shutdown().await;
}
