//! `extension_call` of a `Remote`: its own methods for its own instances, the host params of
//! `authorize`, and what an answer does to the instance.

use std::sync::Arc;

use lapis_domain::{DiagnosticFilter, RemoteState};
use lapis_extensions::MemorySecretStore;
use serde_json::{Map, Value, json};
use tokio::time::Instant;

use crate::sync_backoff::{Ended, Wait};
use crate::test_recorder::Recorder;
use crate::test_remote::{EXT, FakeRemoteSidecar, Rig, Router, install_vault};
use crate::test_remote_store::FakeRemoteStore;
use crate::test_sidecar::install_package;
use crate::test_support::{Bed, wait_until};
use crate::{EngineEvent, ExtensionKind, LapisEngine};

fn sent(rig: &Rig) -> usize {
    rig.sidecar.store.state().requests.len()
}

async fn call(rig: &Rig, method: &str, params: Value) -> crate::Result<Value> {
    rig.engine.extension_call(EXT, method, params).await
}

#[tokio::test]
async fn the_five_methods_work_for_an_own_instance() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    let params = json!({"remoteId": id});
    let answer = call(&rig, "authorize", params.clone()).await.unwrap();
    assert_eq!(answer["authUrl"], "https://example.invalid/auth");
    for method in ["test", "unlock", "lock", "status"] {
        call(&rig, method, params.clone()).await.unwrap();
    }
    // Case in the extension's id does not matter.
    let name = EXT.to_lowercase();
    rig.engine
        .extension_call(&name, "status", params)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_missing_remote_id_and_the_engines_methods_are_refused_with_nothing_sent() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    let before = sent(&rig);
    for method in ["authorize", "test", "unlock", "lock", "status"] {
        let error = call(&rig, method, json!({})).await.unwrap_err();
        assert_eq!(error.code, "extension.callNotAllowed", "{method}");
        assert_eq!(error.message, "remoteId is required");
    }
    let engines = [
        "pushOps",
        "pullOps",
        "configure",
        "forget",
        "hasBlobs",
        "putBlob",
        "getBlob",
        "initialize",
        "compact",
        "shutdown",
        "$/cancel",
        "other",
    ];
    for method in engines {
        let error = call(&rig, method, json!({"remoteId": id}))
            .await
            .unwrap_err();
        assert_eq!(error.code, "extension.callNotAllowed", "{method}");
    }
    let error = call(&rig, "x.ok", json!({"remoteId": 4}))
        .await
        .unwrap_err();
    assert_eq!(error.code, "extension.callNotAllowed");
    assert_eq!(sent(&rig), before);
}

#[tokio::test]
async fn an_unknown_or_foreign_instance_is_remote_not_found() {
    let vault = Arc::new(FakeRemoteStore::default());
    let relay = Arc::new(FakeRemoteStore::default());
    let bed = Bed::new();
    install_vault(&bed, |_| {});
    install_package(&bed, "Relay", ExtensionKind::Remote, "remote:relay");
    let (vault_sidecar, relay_sidecar) = (
        FakeRemoteSidecar::over(&vault),
        FakeRemoteSidecar::over(&relay),
    );
    let mut config = bed.config();
    config.secret_store = Arc::new(MemorySecretStore::default());
    config.sidecar_runner = Arc::new(Router {
        vault: vault_sidecar,
        relay: relay_sidecar,
    });
    let (engine, _) = LapisEngine::open(config).await.unwrap();
    engine.set_enabled(EXT, true).await.unwrap();
    engine.set_enabled("Relay", true).await.unwrap();
    let own = engine
        .add_remote(EXT, json!({"bucket": "b"}), None)
        .await
        .unwrap();
    let theirs = engine.add_remote("Relay", json!({}), None).await.unwrap();
    let before = relay.state().requests.len();

    for id in ["no-such-instance", theirs.remote_id.as_str()] {
        let error = engine
            .extension_call(EXT, "status", json!({"remoteId": id}))
            .await
            .unwrap_err();
        assert_eq!(error.code, "sync.remoteNotFound", "{id}");
        let error = engine
            .extension_call(EXT, "x.peek", json!({"remoteId": id}))
            .await
            .unwrap_err();
        assert_eq!(error.code, "sync.remoteNotFound", "{id}");
    }
    assert_eq!(relay.state().requests.len(), before);
    let ok = engine
        .extension_call(EXT, "status", json!({"remoteId": own.remote_id}))
        .await;
    assert!(ok.is_ok());
    engine.shutdown().await;
}

#[tokio::test]
async fn x_methods_go_with_or_without_an_instance_and_start_a_process_that_stays() {
    let rig = Rig::new().await;
    assert_eq!(
        rig.sidecar.spawns.load(std::sync::atomic::Ordering::SeqCst),
        0
    );
    let answer = call(&rig, "x.ping", json!({"n": 1})).await.unwrap();
    assert_eq!(answer, json!({"echo": {"n": 1}}));
    call(&rig, "x.ping", Value::Null).await.unwrap();
    assert_eq!(
        rig.sidecar.spawns.load(std::sync::atomic::Ordering::SeqCst),
        1
    );
    let listed = rig.engine.extension_processes().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].kind, ExtensionKind::Remote);

    let id = rig.add("a").await.remote_id;
    let answer = call(&rig, "x.ping", json!({"remoteId": id})).await.unwrap();
    assert_eq!(answer["echo"]["remoteId"], json!(id));
    assert_eq!(
        rig.sidecar.spawns.load(std::sync::atomic::Ordering::SeqCst),
        1
    );
}

#[tokio::test]
async fn authorize_carries_the_host_params_and_the_answer_comes_back() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    let mut host = Map::new();
    host.insert("clientId".into(), json!("providerA-client"));
    host.insert("redirect".into(), json!("host-redirect"));
    rig.engine
        .set_extension_host_params(EXT, host)
        .await
        .unwrap();

    let params = json!({"remoteId": id, "redirect": "mine", "hint": "kept"});
    let answer = call(&rig, "authorize", params).await.unwrap();
    assert_eq!(answer["authUrl"], "https://example.invalid/auth");
    let seen = rig.sidecar.store.requests_of("authorize").remove(0);
    assert_eq!(seen["clientId"], "providerA-client");
    assert_eq!(seen["redirect"], "host-redirect");
    assert_eq!(seen["hint"], "kept");
    // Only `authorize` gets them.
    call(&rig, "x.ping", json!({})).await.unwrap();
    let ping = rig.sidecar.store.requests_of("x.ping").remove(0);
    assert!(ping.get("clientId").is_none());
}

#[tokio::test]
async fn a_status_answer_is_stored_and_one_that_cannot_be_read_is_only_returned() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    let recorder = Recorder::new(&rig.engine);
    let locked = json!({"state": "locked", "code": "remote.locked", "action": "unlock"});
    rig.sidecar
        .store
        .state()
        .status
        .insert(id.clone(), locked.clone());
    let answer = call(&rig, "status", json!({"remoteId": id})).await.unwrap();
    assert_eq!(answer, locked);
    let dto = rig.engine.remotes().await.unwrap().remove(0);
    assert_eq!(dto.status.state, RemoteState::Locked);
    wait_until(|| recorder.count(|e| matches!(e, EngineEvent::RemotesChanged)) > 0).await;
    let changed = |e: &EngineEvent| matches!(e, EngineEvent::SyncStateChanged { .. });
    assert_eq!(recorder.count(changed), 1);

    let odd = json!({"state": "no-such-state"});
    rig.sidecar
        .store
        .state()
        .status
        .insert(id.clone(), odd.clone());
    let answer = call(&rig, "status", json!({"remoteId": id})).await.unwrap();
    assert_eq!(answer, odd);
    let dto = rig.engine.remotes().await.unwrap().remove(0);
    assert_eq!(dto.status.state, RemoteState::Locked);
}

#[tokio::test]
async fn a_successful_unlock_refreshes_the_status() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    let locked = json!({"state": "locked", "code": "remote.locked"});
    rig.sidecar.store.state().status.insert(id.clone(), locked);
    call(&rig, "status", json!({"remoteId": id})).await.unwrap();
    let recorder = Recorder::new(&rig.engine);

    // The fake clears the lock when it hears `unlock`; the engine then asks `status`.
    call(&rig, "unlock", json!({"remoteId": id, "passphrase": "x"}))
        .await
        .unwrap();
    let dto = rig.engine.remotes().await.unwrap().remove(0);
    assert_eq!(dto.status.state, RemoteState::Ok);
    let methods = rig.sidecar.store.methods();
    assert_eq!(methods.last().map(String::as_str), Some("status"));
    wait_until(|| recorder.count(|e| matches!(e, EngineEvent::RemotesChanged)) > 0).await;
}

#[tokio::test]
async fn a_failed_call_does_not_refresh_and_is_call_failed() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    rig.sidecar
        .store
        .fail("unlock", "remote.bad-passphrase", "wrong");
    let before = rig.sidecar.store.requests_of("status").len();
    let error = call(&rig, "unlock", json!({"remoteId": id}))
        .await
        .unwrap_err();
    assert_eq!(error.code, "extension.callFailed");
    assert_eq!(error.data.unwrap()["code"], "remote.bad-passphrase");
    assert_eq!(rig.sidecar.store.requests_of("status").len(), before);
}

#[tokio::test]
async fn an_instance_waiting_for_the_user_is_free_again_after_a_call_naming_it() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    let inner = rig.engine.shared();
    inner
        .sync
        .backoff
        .report(&id, Ended::NeedsUser, Instant::now());
    assert_eq!(inner.sync.backoff.wait_of(&id), Wait::User);
    call(&rig, "authorize", json!({"remoteId": id}))
        .await
        .unwrap();
    assert_eq!(inner.sync.backoff.wait_of(&id), Wait::None);

    // An answer of the sidecar's own error counts too.
    inner
        .sync
        .backoff
        .report(&id, Ended::NeedsUser, Instant::now());
    rig.sidecar.store.fail("authorize", "remote.failed", "no");
    call(&rig, "authorize", json!({"remoteId": id}))
        .await
        .unwrap_err();
    assert_eq!(inner.sync.backoff.wait_of(&id), Wait::None);
}

#[tokio::test]
async fn an_unlock_passphrase_is_kept_nowhere() {
    const PASSPHRASE: &str = "sentinel-passphrase";
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    let recorder = Recorder::new(&rig.engine);
    let params = json!({"remoteId": id, "passphrase": PASSPHRASE});
    call(&rig, "unlock", params.clone()).await.unwrap();
    rig.sidecar
        .store
        .fail("unlock", "remote.bad-passphrase", "wrong");
    let error = call(&rig, "unlock", params).await.unwrap_err();
    assert!(!format!("{error:?}").contains(PASSPHRASE));
    crate::test_remote::settle().await;

    let all = rig
        .engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    assert!(!format!("{all:?}").contains(PASSPHRASE));
    assert!(!format!("{:?}", recorder.all()).contains(PASSPHRASE));
    let remotes = rig.engine.remotes().await.unwrap();
    assert!(!format!("{remotes:?}").contains(PASSPHRASE));
    rig.engine.shutdown().await;
    let mut found = Vec::new();
    crate::extension_call_tests::files_with(&rig.bed.path("data"), PASSPHRASE, &mut found);
    assert!(found.is_empty(), "{found:?}");
}
