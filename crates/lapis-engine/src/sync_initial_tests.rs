use lapis_domain::Dataset;

use crate::EngineEvent;
use crate::sync_dto::SyncEventState;
use crate::test_support::until;
use crate::test_sync::{Call, Pair};

fn count(events: &[EngineEvent], dataset: Dataset) -> usize {
    let wanted = EngineEvent::InitialSyncComplete { dataset };
    events.iter().filter(|e| **e == wanted).count()
}

#[tokio::test]
async fn nothing_is_pulled_before_a_pass_and_each_dataset_is_told_once_after() {
    let pair = Pair::new(true).await;
    let before = pair.a.sync_status().await.unwrap();
    let synced = Dataset::ALL.iter().filter(|d| d.is_synced()).count();
    assert_eq!(before.initial_pull_done.len(), synced);
    assert!(before.initial_pull_done.values().all(|done| !done));
    let json = serde_json::to_value(&before).unwrap();
    assert_eq!(json["initialPullDone"]["library"], false);
    assert!(json["initialPullDone"].get("joinMailbox").is_none());

    let mut events = pair.a.subscribe();
    let report = pair.a.sync_now(None).await.unwrap().remotes.remove(0);
    assert_eq!(report.state, SyncEventState::Synced);
    let seen = until(&mut events, |e| {
        matches!(
            e,
            EngineEvent::SyncStateChanged {
                state: SyncEventState::Synced,
                ..
            }
        )
    })
    .await;
    let after = pair.a.sync_status().await.unwrap();
    // The test remote carries the six chosen datasets.
    for dataset in Dataset::ALL.into_iter().filter(|d| d.is_synced()) {
        let carried = Dataset::SELECTABLE.contains(&dataset);
        assert_eq!(after.initial_pull_done[&dataset], carried, "{dataset:?}");
        assert_eq!(count(&seen, dataset), usize::from(carried), "{dataset:?}");
    }

    // A second pass, and a pass of the other engine, tell nothing more on A.
    let mut again = pair.a.subscribe();
    pair.a.sync_now(None).await.unwrap();
    pair.b.sync_now(None).await.unwrap();
    pair.a.sync_now(None).await.unwrap();
    while let Ok(event) = again.try_recv() {
        assert!(
            !matches!(event, EngineEvent::InitialSyncComplete { .. }),
            "{event:?}"
        );
    }
    pair.shutdown().await;
}

#[tokio::test]
async fn a_pass_that_fails_in_pull_marks_nothing() {
    let pair = Pair::new(true).await;
    pair.a_remote.fail(Call::Pull, "remote.offline", true);
    let mut events = pair.a.subscribe();
    let report = pair.a.sync_now(None).await.unwrap().remotes.remove(0);
    assert_ne!(report.state, SyncEventState::Synced);
    let status = pair.a.sync_status().await.unwrap();
    assert!(status.initial_pull_done.values().all(|done| !done));
    while let Ok(event) = events.try_recv() {
        assert!(
            !matches!(event, EngineEvent::InitialSyncComplete { .. }),
            "{event:?}"
        );
    }
    // The next pass is the first that counts.
    pair.a.sync_now(None).await.unwrap();
    assert!(pair.a.sync_status().await.unwrap().initial_pull_done[&Dataset::Library]);
    pair.shutdown().await;
}
