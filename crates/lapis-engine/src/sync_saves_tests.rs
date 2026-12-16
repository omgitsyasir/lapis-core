use crate::sync_transport::BLOB_UNAVAILABLE;
use crate::test_support::request;
use crate::test_sync::{Call, FakeTransport, Pair};
use crate::{EngineEvent, VersionVector};

#[tokio::test]
async fn a_fast_forward_follows_the_other_device_only_when_the_files_match_the_head() {
    let pair = Pair::new(true).await;
    pair.a.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.b.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.settle().await;
    let nodes = pair.b.save_nodes(Pair::GAME).await.unwrap();
    assert_eq!(nodes.len(), 1);

    pair.a_bed.put("games/70/save/slot", "after");
    pair.a.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.settle().await;

    assert_eq!(pair.b_bed.read("games/70/save/slot"), "after");
    let nodes = pair.b.save_nodes(Pair::GAME).await.unwrap();
    // No node of B's own: its head is A's node.
    assert_eq!(nodes.len(), 2);
    let newest = &nodes[0];
    assert!(newest.head_of.contains(&pair.a_id) && newest.head_of.contains(&pair.b_id));
    assert!(pair.b.list_conflicts(None).await.unwrap().is_empty());
    assert!(pair.a.list_conflicts(None).await.unwrap().is_empty());
    pair.shutdown().await;
}

#[tokio::test]
async fn changed_files_are_kept_as_a_state_of_their_own_instead_of_being_overwritten() {
    let pair = Pair::new(true).await;
    pair.a.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.b.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.settle().await;
    pair.a_bed.put("games/70/save/slot", "after");
    pair.a.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.b_bed.put("games/70/save/slot", "unsaved");
    let mut events = pair.b.subscribe();
    pair.a.sync_now(None).await.unwrap();
    pair.b.sync_now(None).await.unwrap();
    crate::test_support::until(&mut events, |e| {
        matches!(e, EngineEvent::ConflictDetected { .. })
    })
    .await;
    assert_eq!(pair.b_bed.read("games/70/save/slot"), "unsaved");
    assert_eq!(pair.b.list_conflicts(None).await.unwrap().len(), 1);
    pair.shutdown().await;
}

#[tokio::test]
async fn ops_carried_by_hand_converge_but_the_blobs_stay_behind() {
    let pair = Pair::new(true).await;
    // No instance registered on B: only batches move.
    pair.b.inner().sync.unregister("hub");
    pair.a.snapshot_saves(request(Pair::GAME)).await.unwrap();
    let batch = pair
        .a
        .export_changes(VersionVector::new(), None)
        .await
        .unwrap();
    assert!(!batch.more && !batch.ops.is_empty());

    let report = pair.b.apply_changes(batch.clone()).await.unwrap();
    assert!(report.applied > 0 && report.missing_blobs > 0);
    assert_eq!(report.duplicates, 0);
    let again = pair.b.apply_changes(batch.clone()).await.unwrap();
    assert_eq!(
        (again.applied, again.duplicates),
        (0, batch.ops.len() as u32)
    );

    let nodes = pair.b.save_nodes(Pair::GAME).await.unwrap();
    let theirs = nodes.iter().find(|n| n.device_id == pair.a_id).unwrap();
    assert!(!theirs.blobs_local);
    let missing = pair
        .b
        .fetch_save(Pair::GAME, &theirs.save_id)
        .await
        .unwrap_err();
    assert_eq!(missing.code, "sync.blobMissing");
    assert_eq!(missing.data.unwrap()["retryable"], false);
    let unknown = pair
        .b
        .fetch_save(Pair::GAME, &"0".repeat(64))
        .await
        .unwrap_err();
    assert_eq!(unknown.code, "saves.snapshotMissing");

    // A refuses what is over the limits or malformed, whole.
    let mut malformed = batch.clone();
    malformed.ops.push(serde_json::json!({"opId": "x"}));
    let refused = pair.b.apply_changes(malformed).await.unwrap_err();
    assert_eq!(refused.code, "sync.invalidBatch");
    let mut schema = batch;
    schema.schema = 2;
    assert_eq!(
        pair.b.apply_changes(schema).await.unwrap_err().code,
        "sync.invalidBatch"
    );
    pair.shutdown().await;
}

#[tokio::test]
async fn export_honours_the_version_vector_and_the_limit() {
    let pair = Pair::new(true).await;
    let all = pair
        .a
        .export_changes(VersionVector::new(), None)
        .await
        .unwrap();
    assert!(all.ops.len() > 3);
    let first = pair
        .a
        .export_changes(VersionVector::new(), Some(3))
        .await
        .unwrap();
    assert_eq!((first.ops.len(), first.more), (3, true));
    let rest = pair
        .a
        .export_changes(first.next.clone(), None)
        .await
        .unwrap();
    assert_eq!(first.ops.len() + rest.ops.len(), all.ops.len());
    assert!(!rest.more);
    let nothing = pair.a.export_changes(all.next.clone(), None).await.unwrap();
    assert!(nothing.ops.is_empty());
    pair.shutdown().await;
}

#[tokio::test]
async fn a_save_is_fetched_with_progress_and_restored_from_a_node() {
    let pair = Pair::new(true).await;
    pair.a.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.a.sync_now(None).await.unwrap();
    // B has the ops but no blobs: apply by hand, then bring a transport in.
    pair.b.inner().sync.unregister("hub");
    let batch = pair
        .a
        .export_changes(VersionVector::new(), None)
        .await
        .unwrap();
    pair.b.apply_changes(batch).await.unwrap();
    let node = pair.b.save_nodes(Pair::GAME).await.unwrap().remove(0);
    assert!(!node.blobs_local);

    let late = FakeTransport::new("late", &pair.hub);
    pair.b.inner().sync.register(late.clone());
    late.fail(Call::GetBlob, BLOB_UNAVAILABLE, true);
    let retry = pair
        .b
        .fetch_save(Pair::GAME, &node.save_id)
        .await
        .unwrap_err();
    assert_eq!(retry.code, "sync.blobMissing");
    assert_eq!(retry.data.unwrap()["retryable"], true);

    let mut events = pair.b.subscribe();
    pair.b.fetch_save(Pair::GAME, &node.save_id).await.unwrap();
    let seen = crate::test_support::until(&mut events, |e| {
        matches!(e, EngineEvent::SaveFetchProgress { bytes_done, bytes_total, .. } if bytes_done == bytes_total)
    })
    .await;
    assert!(!seen.is_empty());
    assert!(pair.b.save_nodes(Pair::GAME).await.unwrap()[0].blobs_local);

    // A node of the history restores like any save, fetched first when need be.
    pair.b_bed.put("games/70/save/slot", "changed here");
    pair.b
        .restore_saves(request(Pair::GAME), &node.save_id)
        .await
        .unwrap();
    assert_eq!(pair.b_bed.read("games/70/save/slot"), "before");
    pair.shutdown().await;
}

#[tokio::test]
async fn an_instance_without_the_blob_lets_the_next_one_deliver_it() {
    use crate::sync_transport::BLOB_NOT_FOUND;
    let pair = Pair::new(true).await;
    pair.a.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.a.sync_now(None).await.unwrap();
    pair.b.inner().sync.unregister("hub");
    let batch = pair
        .a
        .export_changes(VersionVector::new(), None)
        .await
        .unwrap();
    pair.b.apply_changes(batch).await.unwrap();
    let node = pair.b.save_nodes(Pair::GAME).await.unwrap().remove(0);

    // The first says it holds the blob and then doesn't have it.
    // For a save asked for by hand, the next instance is tried.
    let first = FakeTransport::new("first", &pair.hub);
    first.fail(Call::GetBlob, BLOB_NOT_FOUND, false);
    pair.b.inner().sync.register(first.clone());
    pair.b
        .inner()
        .sync
        .register(FakeTransport::new("second", &pair.hub));
    pair.b.fetch_save(Pair::GAME, &node.save_id).await.unwrap();
    assert!(!first.fetched.lock().unwrap().is_empty());
    assert!(pair.b.save_nodes(Pair::GAME).await.unwrap()[0].blobs_local);
    pair.shutdown().await;
}

#[tokio::test]
async fn a_pass_goes_on_when_an_instance_does_not_have_a_blob_it_said_it_had() {
    use crate::sync_transport::BLOB_NOT_FOUND;
    let pair = Pair::new(true).await;
    pair.a.snapshot_saves(request(Pair::GAME)).await.unwrap();
    pair.a.sync_now(None).await.unwrap();
    pair.b.inner().sync.unregister("hub");
    let first = FakeTransport::new("first", &pair.hub);
    first.fail(Call::GetBlob, BLOB_NOT_FOUND, false);
    pair.b.inner().sync.register(first.clone());
    let report = pair.b.sync_now(None).await.unwrap().remotes.remove(0);
    assert!(report.error.is_none(), "{:?}", report.error);
    assert!(!first.fetched.lock().unwrap().is_empty());
    pair.shutdown().await;
}
