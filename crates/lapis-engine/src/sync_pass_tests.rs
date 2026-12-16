use lapis_domain::GameMetadata;

use crate::sync_dto::SyncEventState;
use crate::test_support::{Bed, request, until};
use crate::test_sync::{Call, Pair};
use crate::{EngineEvent, SyncStatusState};

fn notes(text: &str) -> GameMetadata {
    GameMetadata {
        notes: Some(text.to_owned()),
        ..Default::default()
    }
}

#[tokio::test]
async fn two_engines_converge_on_edits_playtime_sessions_and_saves() {
    let pair = Pair::new(true).await;
    let id = Pair::GAME;
    pair.a.set_metadata(id, notes("from A")).await.unwrap();
    let mut events = pair.a.subscribe();
    pair.a.launch(request(id)).await.unwrap();
    pair.a_bed.runner.exit(0);
    until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;

    pair.settle().await;

    let on_b = pair.b.game(id).await.unwrap().unwrap();
    assert_eq!(on_b.metadata.notes.as_deref(), Some("from A"));
    assert_eq!(on_b.playtime.devices[&pair.a_id].sessions, 1);
    let now = chrono::Utc::now();
    let day = chrono::Duration::days(1);
    let seen = pair.b.play_sessions(now - day, now + day, Some(id)).await;
    assert_eq!(seen.unwrap()[0].device_id, pair.a_id);
    let nodes = pair.b.save_nodes(id).await.unwrap();
    assert!(!nodes.is_empty());
    assert!(nodes.iter().all(|node| node.blobs_local));

    // B's edit flows back.
    pair.b.set_metadata(id, notes("from B")).await.unwrap();
    pair.settle().await;
    let on_a = pair.a.game(id).await.unwrap().unwrap();
    assert_eq!(on_a.metadata.notes.as_deref(), Some("from B"));

    // Nothing is sent back to the instance it came from, and a second round moves nothing.
    let from = |engine: &str, remote: &crate::test_sync::FakeTransport| {
        let sent = remote.sent.lock().unwrap();
        sent.iter().filter(|(device, _)| device == engine).count()
    };
    assert_eq!(from(&pair.a_id, &pair.b_remote), 0);
    assert_eq!(from(&pair.b_id, &pair.a_remote), 0);
    assert!(from(&pair.a_id, &pair.a_remote) > 0 && from(&pair.b_id, &pair.b_remote) > 0);
    let sent = pair.hub.state().received;
    for engine in [&pair.a, &pair.b, &pair.a] {
        let report = engine.sync_now(None).await.unwrap().remotes.remove(0);
        // Its own ops come back from the hub, and are held already.
        assert_eq!((report.pushed, report.applied), (0, 0));
    }
    assert_eq!(pair.hub.state().received, sent);
    pair.shutdown().await;
}

#[tokio::test]
async fn the_position_and_cursor_survive_a_reopen() {
    let pair = Pair::new(true).await;
    pair.settle().await;
    pair.a.shutdown().await;
    let state = pair.a_bed.store().remote_state("hub").unwrap();
    assert!(state.pushed_seq > 0);
    assert!(state.cursor.is_some());
    assert!(state.last_ok_at.is_some());
    let (a, _) = pair.a_bed.open().await;
    a.inner().sync.register(pair.a_remote.clone());
    let report = a.sync_now(None).await.unwrap().remotes.remove(0);
    assert_eq!((report.pulled, report.pushed), (0, 0));
    a.shutdown().await;
    pair.b.shutdown().await;
}

#[tokio::test]
async fn an_interrupted_pass_resumes_where_it_stopped() {
    let pair = Pair::new(true).await;
    // A offline for its push: nothing reaches the hub, and the failure is reported.
    pair.a_remote.fail(Call::Push, "remote.offline", true);
    let mut events = pair.a.subscribe();
    let failed = pair.a.sync_now(None).await.unwrap().remotes.remove(0);
    assert_eq!(failed.state, SyncEventState::Offline);
    assert_eq!(failed.error.unwrap().code, "remote.offline");
    let seen = until(&mut events, |e| {
        matches!(
            e,
            EngineEvent::SyncStateChanged {
                state: SyncEventState::Offline,
                ..
            }
        )
    })
    .await;
    assert!(seen.iter().any(|e| matches!(
        e,
        EngineEvent::SyncStateChanged {
            state: SyncEventState::Syncing,
            ..
        }
    )));
    assert_eq!(pair.hub.state().ops.len(), 0);
    let status = pair.a.sync_status().await.unwrap();
    assert_eq!(status.state, SyncStatusState::Offline);
    assert!(status.pending_ops > 0);

    let done = pair.a.sync_now(None).await.unwrap().remotes.remove(0);
    assert!(done.error.is_none() && done.pushed > 0);
    let status = pair.a.sync_status().await.unwrap();
    assert_eq!(
        (status.state, status.pending_ops),
        (SyncStatusState::Idle, 0)
    );
    {
        let hub = pair.hub.state();
        assert_eq!(hub.received, hub.ops.len());
    }

    // B's pull is cut after its first page; the next pass continues from that cursor.
    *pair.b_remote.page.lock().unwrap() = 2;
    pair.b_remote
        .fail_after(Call::Pull, 1, "remote.offline", true);
    let cut = pair.b.sync_now(None).await.unwrap().remotes.remove(0);
    assert_eq!((cut.pulled, cut.state), (2, SyncEventState::Offline));
    let resumed = pair.b.sync_now(None).await.unwrap().remotes.remove(0);
    assert!(resumed.error.is_none());
    let pulls = pair.hub.state().pulls.clone();
    let from_start = pulls.iter().filter(|cursor| cursor.is_none()).count();
    // A's first pass and B's first page; nothing starts over.
    assert_eq!(from_start, 2);
    assert!(pulls.contains(&Some("2".to_owned())));
    pair.shutdown().await;
}

#[tokio::test]
async fn an_instance_that_cannot_be_used_reports_why_and_pulls_nothing() {
    let pair = Pair::new(true).await;
    pair.a.sync_now(None).await.unwrap();
    let mut events = pair.b.subscribe();
    pair.b_remote.status.lock().unwrap().state =
        crate::sync_transport::TransportState::AuthRequired;
    let pulls = pair.hub.state().pulls.len();
    let report = pair.b.sync_now(None).await.unwrap().remotes.remove(0);
    assert_eq!(report.state, SyncEventState::AuthRequired);
    assert_eq!(report.error.as_ref().unwrap().code, "remote.auth-required");
    assert_eq!(pair.hub.state().pulls.len(), pulls);
    until(&mut events, |e| {
        matches!(
            e,
            EngineEvent::SyncStateChanged {
                state: SyncEventState::AuthRequired,
                ..
            }
        )
    })
    .await;
    assert_eq!(
        pair.b.sync_status().await.unwrap().state,
        SyncStatusState::Error
    );

    // Naming the instance turns its failure into the call's error.
    let failed = pair.b.sync_now(Some("hub")).await.unwrap_err();
    assert_eq!(failed.code, "sync.remoteFailed");
    assert_eq!(failed.data.unwrap()["code"], "remote.auth-required");
    let unknown = pair.b.sync_now(Some("nowhere")).await.unwrap_err();
    assert_eq!(unknown.code, "sync.remoteNotFound");
    pair.shutdown().await;
}

#[tokio::test]
async fn without_an_instance_there_is_no_pass() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    let status = engine.sync_status().await.unwrap();
    assert_eq!(status.state, SyncStatusState::Disabled);
    assert!(engine.sync_now(None).await.unwrap().remotes.is_empty());
    assert_eq!(
        engine.sync_now(Some("hub")).await.unwrap_err().code,
        "sync.remoteNotFound"
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn a_change_is_announced_once() {
    let pair = Pair::new(true).await;
    pair.a
        .set_metadata(Pair::GAME, notes("from A"))
        .await
        .unwrap();
    pair.a.sync_now(None).await.unwrap();
    let mut events = pair.b.subscribe();
    pair.b.sync_now(None).await.unwrap();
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
    let changed = seen
        .iter()
        .filter(|e| {
            **e == EngineEvent::GameChanged {
                game_id: Pair::GAME,
            }
        })
        .count();
    assert_eq!(changed, 1);
    pair.shutdown().await;
}
