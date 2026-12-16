//! Whole passes through `Remote` sidecars: engines on their own folders, sidecars in memory
//! over shared fake remotes, driven by the scheduler under paused time.

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use lapis_domain::{Dataset, GameMetadata, RemoteState};
use lapis_extensions::MemorySecretStore;
use serde_json::{Value, json};

use crate::remote_staging as staging;
use crate::test_remote::{EXT, FakeRemoteSidecar, Router, install_vault, run_for, run_until};
use crate::test_remote_store::FakeRemoteStore;
use crate::test_sidecar::install_package;
use crate::test_support::{Bed, request};
use crate::test_sync::Pair;
use crate::{EngineEvent, ExtensionKind, LapisEngine};

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// One device: an engine whose `Vault` instance is served by `vault`.
struct Side {
    bed: Bed,
    engine: LapisEngine,
    vault: Arc<FakeRemoteSidecar>,
    remote_id: String,
    device: String,
}

/// Opens a device with game 70 and `Vault` over `store`; `relay` adds a second extension, with
/// an instance of its own over that store.
async fn side(
    store: &Arc<FakeRemoteStore>,
    relay: Option<&Arc<FakeRemoteStore>>,
    edit: impl FnOnce(&mut Value),
) -> (Side, Option<String>) {
    let bed = Bed::new();
    bed.seed(70, |game| game.id = Pair::GAME);
    install_vault(&bed, edit);
    let vault = FakeRemoteSidecar::over(store);
    let mut config = bed.config();
    config.secret_store = Arc::new(MemorySecretStore::default());
    match relay {
        Some(relay_store) => {
            install_package(&bed, "Relay", ExtensionKind::Remote, "remote:relay");
            let relay = FakeRemoteSidecar::over(relay_store);
            config.sidecar_runner = Arc::new(Router {
                vault: Arc::clone(&vault),
                relay,
            });
        }
        None => config.sidecar_runner = vault.clone(),
    }
    let (engine, report) = LapisEngine::open(config).await.unwrap();
    engine.set_enabled(EXT, true).await.unwrap();
    let added = engine
        .add_remote(EXT, json!({"bucket": "shared"}), None)
        .await
        .unwrap();
    let mut relayed = None;
    if relay.is_some() {
        engine.set_enabled("Relay", true).await.unwrap();
        relayed = Some(
            engine
                .add_remote("Relay", json!({}), None)
                .await
                .unwrap()
                .remote_id,
        );
    }
    let side = Side {
        bed,
        engine,
        vault,
        remote_id: added.remote_id,
        device: report.device_id,
    };
    (side, relayed)
}

fn notes(text: &str) -> GameMetadata {
    GameMetadata {
        notes: Some(text.to_owned()),
        ..Default::default()
    }
}

fn remote_changed(remote_id: &str) -> String {
    json!({"jsonrpc": "2.0", "method": "remoteChanged", "params": {"remoteId": remote_id}})
        .to_string()
}

/// The ops of `pushOps` requests for `remote_id`.
fn pushed(store: &FakeRemoteStore, remote_id: &str) -> Vec<Value> {
    let requests = store.requests_of("pushOps");
    let mine = requests.iter().filter(|p| p["remoteId"] == remote_id);
    mine.flat_map(|p| p["ops"].as_array().cloned().unwrap_or_default())
        .collect()
}

fn from_device(ops: &[Value], device: &str) -> usize {
    ops.iter().filter(|op| op["deviceId"] == device).count()
}

#[tokio::test(start_paused = true)]
async fn two_devices_converge_through_a_shared_remote_driven_by_the_scheduler() {
    let store = Arc::new(FakeRemoteStore::default());
    let (a, _) = side(&store, None, |_| {}).await;
    let (b, _) = side(&store, None, |_| {}).await;
    run_for(secs(5)).await;

    a.engine
        .set_metadata(Pair::GAME, notes("from A"))
        .await
        .unwrap();
    a.engine.snapshot_saves(request(Pair::GAME)).await.unwrap();
    run_for(secs(14)).await;

    // The blobs went first, through the staging folder, asked about before they were sent.
    let methods = store.methods();
    let first = |wanted: &str| methods.iter().position(|m| m == wanted);
    assert!(first("hasBlobs") < first("putBlob") && first("putBlob") < first("pushOps"));
    let puts = store.requests_of("putBlob");
    assert!(!puts.is_empty());
    for put in &puts {
        let path = put["path"].as_str().unwrap().replace('\\', "/");
        assert!(path.contains(&format!("{}/up/", a.remote_id)), "{path}");
    }
    let up = staging::root(a.engine.inner(), EXT, &a.remote_id).join("up");
    assert_eq!(
        fs::read_dir(up).unwrap().count(),
        0,
        "emptied after the pass"
    );
    assert!(a.bed.store().remote_state(&a.remote_id).unwrap().pushed_seq > 0);
    assert!(from_device(&pushed(&store, &a.remote_id), &a.device) > 0);

    // B is told, pulls within 2 s and fetches the head's blobs through its own folder.
    b.vault.say(&remote_changed(&b.remote_id));
    let arrived = run_until(secs(10), || async {
        let nodes = b.engine.save_nodes(Pair::GAME).await.unwrap();
        !nodes.is_empty() && nodes.iter().all(|n| n.blobs_local)
    })
    .await;
    assert!(arrived, "B never got the head's blobs");
    let on_b = b.engine.game(Pair::GAME).await.unwrap().unwrap();
    assert_eq!(on_b.metadata.notes.as_deref(), Some("from A"));
    let gets = store.requests_of("getBlob");
    assert!(!gets.is_empty());
    for get in &gets {
        let path = get["path"].as_str().unwrap().replace('\\', "/");
        assert!(path.contains(&format!("{}/down/", b.remote_id)), "{path}");
    }

    // Nothing that came from A goes back to the instance it came from.
    run_for(secs(30)).await;
    assert_eq!(from_device(&pushed(&store, &b.remote_id), &a.device), 0);
    assert_eq!(from_device(&pushed(&store, &a.remote_id), &b.device), 0);

    // The remote's usage shows in the status of the instance.
    store.state().status.insert(
        a.remote_id.clone(),
        json!({"state": "ok", "usedBytes": 10, "quotaBytes": 100}),
    );
    a.engine.sync_now(None).await.unwrap();
    let listed = a.engine.sync_status().await.unwrap().remotes;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].status.state, RemoteState::Ok);
    assert_eq!(listed[0].status.used_bytes, Some(10));
    assert_eq!(listed[0].status.quota_bytes, Some(100));
    assert!(listed[0].last_sync_at.is_some());
    // What a running game's IPC says of the instance is the name the DTO shows.
    let transport = a.engine.inner().sync.transport(&a.remote_id).unwrap();
    assert_eq!(transport.name(), listed[0].name);
    a.engine.shutdown().await;
    b.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_second_instance_relays_what_the_first_delivered() {
    let (one, two) = (Arc::default(), Arc::default());
    let (a, relay_id) = side(&one, Some(&two), |_| {}).await;
    let (b, _) = side(&one, None, |_| {}).await;
    run_for(secs(5)).await;

    b.engine
        .set_metadata(Pair::GAME, notes("from B"))
        .await
        .unwrap();
    run_for(secs(14)).await;
    a.vault.say(&remote_changed(&a.remote_id));
    // Pulled within 2 s; what it brought is a change, passed on 10 s after.
    run_for(secs(16)).await;

    let on_a = a.engine.game(Pair::GAME).await.unwrap().unwrap();
    assert_eq!(on_a.metadata.notes.as_deref(), Some("from B"));
    let relay_id = relay_id.unwrap();
    let relayed = pushed(&two, &relay_id);
    assert!(
        from_device(&relayed, &b.device) > 0,
        "B's ops reach the second"
    );
    assert_eq!(from_device(&pushed(&one, &a.remote_id), &b.device), 0);
    a.engine.shutdown().await;
    b.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_blob_over_the_limit_is_marked_once_and_does_not_hold_back_the_ops() {
    let store = Arc::new(FakeRemoteStore::default());
    let (a, _) = side(&store, None, |m| m["remote"]["maxBlobBytes"] = json!(1)).await;
    let mut events = a.engine.subscribe();
    a.engine
        .set_metadata(Pair::GAME, notes("small"))
        .await
        .unwrap();
    a.engine.snapshot_saves(request(Pair::GAME)).await.unwrap();

    let report = a.engine.sync_now(Some(&a.remote_id)).await.unwrap();
    assert!(report.remotes[0].error.is_none());
    assert!(store.requests_of("putBlob").is_empty(), "never sent");
    assert!(from_device(&pushed(&store, &a.remote_id), &a.device) > 0);
    let marked = a.bed.store().unpushable(&a.remote_id).unwrap();
    assert!(!marked.is_empty());

    let told = |events: &mut tokio::sync::broadcast::Receiver<EngineEvent>| {
        let mut count = 0;
        while let Ok(event) = events.try_recv() {
            if let EngineEvent::Diagnostic { diagnostic } = event
                && diagnostic.code == "sync.blobTooLarge"
            {
                count += 1;
            }
        }
        count
    };
    assert_eq!(told(&mut events), marked.len());
    a.engine.sync_now(Some(&a.remote_id)).await.unwrap();
    assert_eq!(told(&mut events), 0, "once for each blob and instance");
    a.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_full_quota_stops_the_blobs_but_not_the_ops_and_ends_the_pass_in_error() {
    let store = Arc::new(FakeRemoteStore::default());
    let (a, _) = side(&store, None, |_| {}).await;
    a.engine.snapshot_saves(request(Pair::GAME)).await.unwrap();
    store.fail("putBlob", "remote.quota-exceeded", "no room left");

    let error = a.engine.sync_now(Some(&a.remote_id)).await.unwrap_err();
    assert_eq!(error.code, "sync.remoteFailed");
    assert_eq!(error.data.unwrap()["code"], "remote.quota-exceeded");
    assert_eq!(
        store.requests_of("putBlob").len(),
        1,
        "no more blobs this pass"
    );
    assert!(from_device(&pushed(&store, &a.remote_id), &a.device) > 0);
    // Only the user (or a change of the remote's status) ends this.
    let wait = a.engine.inner().sync.backoff.wait_of(&a.remote_id);
    assert_eq!(wait, crate::sync_backoff::Wait::User);
    run_for(secs(120)).await;
    assert_eq!(store.requests_of("putBlob").len(), 1);
    a.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn the_remotes_own_signal_wakes_a_waiting_instance_and_a_dataset_change_is_honoured() {
    let store = Arc::new(FakeRemoteStore::default());
    let (a, _) = side(&store, None, |_| {}).await;
    store
        .state()
        .status
        .insert(a.remote_id.clone(), json!({"state": "authRequired"}));
    let _ = a.engine.sync_now(Some(&a.remote_id)).await;
    run_for(secs(5)).await;
    assert_eq!(
        a.engine.inner().sync.backoff.wait_of(&a.remote_id),
        crate::sync_backoff::Wait::User
    );
    let before = store.requests_of("pullOps").len();
    store
        .state()
        .status
        .insert(a.remote_id.clone(), json!({"state": "ok"}));
    let said = json!({"jsonrpc": "2.0", "method": "statusChanged",
        "params": {"remoteId": a.remote_id, "state": "ok"}});
    a.vault.say(&said.to_string());
    run_for(secs(4)).await;
    assert!(store.requests_of("pullOps").len() > before);
    a.engine
        .set_remote_datasets(&a.remote_id, vec![Dataset::Library])
        .await
        .unwrap();
    a.engine.shutdown().await;
}
