use crate::test_support::{Bed, request, until};
use crate::{ConflictReason, EngineEvent, SaveChange};

#[tokio::test]
async fn saves_are_snapshotted_listed_and_restored_with_their_conflicts() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();

    let first = engine.snapshot_saves(request(id)).await.unwrap();
    assert_eq!(first.change, SaveChange::FirstSeen);
    let original = first.fingerprint.unwrap();

    bed.put("games/70/save/slot", "outside");
    let second = engine.snapshot_saves(request(id)).await.unwrap();
    assert_eq!(second.change, SaveChange::ChangedOutside);
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::SaveConflict { .. })
    })
    .await;
    assert_eq!(
        seen,
        [EngineEvent::SaveConflict {
            game_id: id,
            reason: ConflictReason::ChangedOutside,
            save_id: second.fingerprint.clone(),
        }]
    );

    bed.put("games/70/save/slot", "unrecorded");
    let restored = engine.restore_saves(request(id), &original).await.unwrap();
    assert!(restored.diverged);
    assert_eq!(bed.read("games/70/save/slot"), "before");
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::SaveConflict { .. })
    })
    .await;
    assert_eq!(
        seen,
        [EngineEvent::SaveConflict {
            game_id: id,
            reason: ConflictReason::Diverged,
            save_id: restored.preserved.clone(),
        }]
    );

    let history = engine.save_history(id, 10).await.unwrap();
    assert_eq!(history.len(), 4);
    assert_eq!(history[0].save_id, original);
    assert_eq!(engine.save_history(id, 1).await.unwrap().len(), 1);

    let missing = engine
        .restore_saves(request(id), "saves:blake3:00")
        .await
        .unwrap_err();
    assert_eq!(missing.code, "saves.snapshotMissing");
    engine.shutdown().await;
}
