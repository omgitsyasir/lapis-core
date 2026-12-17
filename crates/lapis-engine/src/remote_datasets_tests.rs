//! A dataset an instance newly carries is pushed from the start
//! (`protocol/v1/lapis-sync.md` §6.8): its push position goes back to 0 with the change.

use chrono::Utc;
use lapis_domain::Dataset;
use serde_json::Value;

use crate::LapisEngine;
use crate::test_remote::Rig;
use crate::test_remote_store::PushHook;

/// The ops the fake remote holds, by kind.
fn held(rig: &Rig, kind: &str) -> usize {
    let state = rig.sidecar.store.state();
    state.ops.iter().filter(|op| op["kind"] == kind).count()
}

fn pushes(rig: &Rig) -> usize {
    rig.sidecar.store.requests_of("pushOps").len()
}

/// A rig with a game and a finished play session on it: one library op and one history op.
async fn with_history() -> (Rig, String) {
    let mut game = None;
    let rig = Rig::build(|bed| game = Some(bed.game(70)), |_: &mut Value| {}).await;
    let (store, device) = {
        let inner = rig.engine.shared();
        (inner.store.clone(), inner.device_id.clone())
    };
    let started = Utc::now() - chrono::Duration::minutes(30);
    let session = store
        .start_session(game.unwrap(), &device, started)
        .unwrap();
    store.end_session(session.id, Utc::now()).unwrap();
    let remote = rig.add("shared").await;
    (rig, remote.remote_id)
}

fn pushed_seq(engine: &LapisEngine, id: &str) -> i64 {
    engine.shared().store.remote_state(id).unwrap().pushed_seq
}

#[tokio::test]
async fn a_dataset_enabled_later_pushes_its_history() {
    let (rig, id) = with_history().await;
    rig.engine
        .set_remote_datasets(&id, vec![Dataset::Library])
        .await
        .unwrap();
    rig.engine.sync_now(Some(&id)).await.unwrap();
    assert_eq!(held(&rig, "session"), 0);
    assert!(held(&rig, "game") > 0);
    let moved = pushed_seq(&rig.engine, &id);
    assert!(moved > 0);

    let dto = rig
        .engine
        .set_remote_datasets(&id, vec![Dataset::Library, Dataset::History])
        .await
        .unwrap();
    assert!(dto.datasets.contains(&Dataset::History));
    rig.engine.sync_now(Some(&id)).await.unwrap();
    // The history that was there before reaches the remote, and the library ops sent again
    // are not kept twice.
    assert_eq!(held(&rig, "session"), 1);
    let games = held(&rig, "game");
    assert!(games > 0);

    // A second pass has nothing more to push.
    let before = pushes(&rig);
    rig.engine.sync_now(Some(&id)).await.unwrap();
    assert_eq!(pushes(&rig), before);
    assert_eq!(held(&rig, "session"), 1);
    assert_eq!(held(&rig, "game"), games);
}

#[tokio::test]
async fn narrowing_datasets_does_not_restart_the_push() {
    let (rig, id) = with_history().await;
    rig.engine.sync_now(Some(&id)).await.unwrap();
    assert_eq!(held(&rig, "session"), 1);
    let moved = pushed_seq(&rig.engine, &id);
    assert!(moved > 0);

    rig.engine
        .set_remote_datasets(&id, vec![Dataset::Library])
        .await
        .unwrap();
    // Nothing was written since, so a woken pass moves nothing and the position stays.
    assert!(pushed_seq(&rig.engine, &id) >= moved);
    let before = pushes(&rig);
    rig.engine.sync_now(Some(&id)).await.unwrap();
    assert_eq!(pushes(&rig), before);
    assert_eq!(held(&rig, "session"), 1);

    // Turning the opt-in off, or leaving it as it was, restarts nothing either.
    rig.engine
        .set_remote_private_datasets(&id, false)
        .await
        .unwrap();
    assert!(pushed_seq(&rig.engine, &id) >= moved);
}

#[tokio::test]
async fn a_pass_running_during_a_restart_cannot_skip_the_history() {
    let (rig, id) = with_history().await;
    rig.engine
        .set_remote_datasets(&id, vec![Dataset::Library])
        .await
        .unwrap();
    rig.engine.sync_now(Some(&id)).await.unwrap();
    assert_eq!(held(&rig, "session"), 0);
    let store = rig.engine.shared().store.clone();

    // A pass reads the generation, the datasets grow, and then the pass advances.
    let before = store.remote_state(&id).unwrap();
    assert!(before.pushed_seq > 0);
    rig.engine
        .set_remote_datasets(&id, vec![Dataset::Library, Dataset::History])
        .await
        .unwrap();
    store
        .advance_pushed(&id, before.pushed_seq + 100, before.push_generation)
        .unwrap();
    let after = store.remote_state(&id).unwrap();
    assert_eq!(after.pushed_seq, 0);
    assert_eq!(after.push_generation, before.push_generation + 1);

    // The next pass pushes the history.
    rig.engine.sync_now(Some(&id)).await.unwrap();
    assert_eq!(held(&rig, "session"), 1);
}

#[tokio::test]
async fn a_restart_during_a_real_pass_ends_the_pass_and_the_next_pushes_everything() {
    let (rig, id) = with_history().await;
    rig.engine
        .set_remote_datasets(&id, vec![Dataset::Library])
        .await
        .unwrap();
    // The datasets grow while the first batch of the pass is in flight, as another thread of
    // the host could make them: the restart is the real store write.
    let store = rig.engine.shared().store.clone();
    let (target, grown) = (id.clone(), [Dataset::Library, Dataset::History]);
    let hook = PushHook(std::sync::Arc::new(move || {
        store
            .set_remote_datasets(&target, &grown, Utc::now(), true)
            .unwrap();
    }));
    rig.sidecar.store.state().on_push = Some(hook);
    let pass = rig.engine.sync_now(Some(&id));
    tokio::time::timeout(std::time::Duration::from_secs(20), pass)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pushes(&rig), 1);
    assert_eq!(pushed_seq(&rig.engine, &id), 0);
    assert_eq!(held(&rig, "session"), 0);

    // The host tells the instance what it now carries; the next pass pushes the whole history.
    rig.engine
        .set_remote_datasets(&id, vec![Dataset::Library, Dataset::History])
        .await
        .unwrap();
    assert_eq!(pushed_seq(&rig.engine, &id), 0);
    rig.engine.sync_now(Some(&id)).await.unwrap();
    assert_eq!(held(&rig, "session"), 1);
}
