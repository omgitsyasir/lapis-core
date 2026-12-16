use crate::test_support::{request, until};
use crate::test_sync::Pair;
use crate::{ConflictChoice, ConflictSideKind, EngineEvent};

/// Both devices saved the same state; then A moved on and B changed its files without
/// saving, so that B's next pass can't follow A. Returns with the conflict listed on both.
async fn diverged() -> Pair {
    let pair = Pair::new(true).await;
    pair.a.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.b.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.settle().await;
    pair.a_bed.put("games/70/save/slot", "from A");
    pair.a.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.b_bed.put("games/70/save/slot", "from B");
    // A pushes, B finds A ahead and its own files unsaved, A then learns of B's state.
    pair.settle().await;
    pair
}

#[tokio::test]
async fn a_diverged_history_is_a_conflict_on_both_devices() {
    let pair = diverged().await;
    for (engine, own, other) in [
        (&pair.a, &pair.a_id, &pair.b_id),
        (&pair.b, &pair.b_id, &pair.a_id),
    ] {
        let found = engine.list_conflicts(Some(Pair::GAME)).await.unwrap();
        assert_eq!(found.len(), 1);
        let conflict = &found[0];
        assert!(conflict.id.starts_with("sc_"));
        assert_eq!(conflict.sides.len(), 2);
        assert_eq!(conflict.sides[0].side, ConflictSideKind::Local);
        assert_eq!(conflict.sides[0].device_id, *own);
        assert_eq!(conflict.sides[1].side, ConflictSideKind::Remote);
        assert_eq!(conflict.sides[1].device_id, *other);
        assert!(
            conflict
                .sides
                .iter()
                .all(|s| s.device_name.is_some() && s.size_bytes > 0)
        );
        assert_eq!(engine.sync_status().await.unwrap().conflicts, 1);
        let nodes = engine.save_nodes(Pair::GAME).await.unwrap();
        assert_eq!(nodes.iter().filter(|n| n.is_head).count(), 2);
    }
    assert!(
        pair.a
            .list_conflicts(None)
            .await
            .unwrap()
            .iter()
            .all(|c| c.game_id == Pair::GAME)
    );
    pair.shutdown().await;
}

#[tokio::test]
async fn keep_remote_restores_the_other_files_and_the_conflict_goes_everywhere() {
    let pair = diverged().await;
    let conflict = pair.b.list_conflicts(None).await.unwrap().remove(0);
    let mut on_a = pair.a.subscribe();
    let mut on_b = pair.b.subscribe();

    let resolved = pair
        .b
        .resolve_conflict(&conflict.id, ConflictChoice::KeepRemote)
        .await
        .unwrap();
    assert_eq!(pair.b_bed.read("games/70/save/slot"), "from A");
    assert!(pair.b.list_conflicts(None).await.unwrap().is_empty());
    until(&mut on_b, |e| matches!(e, EngineEvent::ConflictResolved { by_device_id, .. } if *by_device_id == pair.b_id)).await;
    let nodes = pair.b.save_nodes(Pair::GAME).await.unwrap();
    let merge = nodes
        .iter()
        .find(|n| n.save_id == resolved.save_id)
        .unwrap();
    assert_eq!(merge.parents.len(), 2);

    pair.settle().await;
    let seen = until(&mut on_a, |e| {
        matches!(e, EngineEvent::ConflictResolved { .. })
    })
    .await;
    assert!(seen.iter().any(
        |e| matches!(e, EngineEvent::ConflictResolved { conflict_id, save_id, .. }
        if *conflict_id == conflict.id && *save_id == resolved.save_id)
    ));
    assert!(pair.a.list_conflicts(None).await.unwrap().is_empty());
    assert_eq!(pair.a_bed.read("games/70/save/slot"), "from A");

    let again = pair
        .b
        .resolve_conflict(&conflict.id, ConflictChoice::KeepRemote)
        .await;
    assert_eq!(again.unwrap_err().code, "sync.conflictNotFound");
    pair.shutdown().await;
}

#[tokio::test]
async fn keep_local_keeps_the_files_and_keep_both_labels_the_other_head() {
    let pair = diverged().await;
    let conflict = pair.b.list_conflicts(None).await.unwrap().remove(0);
    let remote = conflict.sides[1].save_id.clone();
    pair.b
        .resolve_conflict(&conflict.id, ConflictChoice::KeepBoth)
        .await
        .unwrap();
    assert_eq!(pair.b_bed.read("games/70/save/slot"), "from B");
    let nodes = pair.b.save_nodes(Pair::GAME).await.unwrap();
    let label = nodes
        .iter()
        .find(|n| n.save_id == remote)
        .unwrap()
        .label
        .clone();
    assert!(label.unwrap().contains(", 20"));
    assert!(pair.b.list_conflicts(None).await.unwrap().is_empty());
    pair.settle().await;
    assert!(pair.a.list_conflicts(None).await.unwrap().is_empty());
    // The merge node is B's state, and A's head is one of its parents: A follows it.
    assert_eq!(pair.a_bed.read("games/70/save/slot"), "from B");

    let other = diverged().await;
    let conflict = other.b.list_conflicts(None).await.unwrap().remove(0);
    let kept = other
        .b
        .resolve_conflict(&conflict.id, ConflictChoice::KeepLocal)
        .await;
    assert!(kept.is_ok());
    assert_eq!(other.b_bed.read("games/70/save/slot"), "from B");
    pair.shutdown().await;
    other.shutdown().await;
}

#[tokio::test]
async fn a_running_game_cannot_have_its_conflict_resolved() {
    let pair = diverged().await;
    let conflict = pair.b.list_conflicts(None).await.unwrap().remove(0);
    let mut events = pair.b.subscribe();
    pair.b.launch(request(Pair::GAME)).await.unwrap();
    let refused = pair
        .b
        .resolve_conflict(&conflict.id, ConflictChoice::KeepLocal)
        .await;
    assert_eq!(refused.unwrap_err().code, "game.running");
    let unknown = pair
        .b
        .resolve_conflict("sc_nope", ConflictChoice::KeepLocal)
        .await;
    assert_eq!(unknown.unwrap_err().code, "sync.conflictNotFound");
    pair.b_bed.runner.exit(0);
    until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;
    pair.shutdown().await;
}
