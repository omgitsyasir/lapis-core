use std::fs;
use std::sync::atomic::Ordering;

use lapis_domain::{Dataset, DiagnosticFilter, RemoteState};
use lapis_extensions::SecretStore;
use serde_json::{Value, json};

use crate::test_remote::{EXT, Rig, SECRET, SERVICE};
use crate::test_sidecar::install_depot;
use crate::test_support::until;
use crate::{EngineEvent, LapisEngine};

async fn code_of(engine: &LapisEngine, config: Value) -> (&'static str, Option<Value>) {
    let error = engine.add_remote(EXT, config, None).await.unwrap_err();
    (error.code, error.data)
}

fn accounts(rig: &Rig) -> Vec<String> {
    rig.secrets.list(SERVICE).unwrap().unwrap_or_default()
}

#[tokio::test]
async fn a_package_that_is_no_remote_or_is_disabled_or_full_is_refused() {
    let rig = Rig::with(|m| m["remote"]["maxInstances"] = json!(1)).await;
    install_depot(&rig.bed);
    rig.engine.reload().await.unwrap();
    let config = json!({"bucket": "b"});

    let error = rig
        .engine
        .add_remote("Depot", config.clone(), None)
        .await
        .unwrap_err();
    assert_eq!(error.code, "sync.notARemote");
    let error = rig
        .engine
        .add_remote("Nothing", config.clone(), None)
        .await
        .unwrap_err();
    assert_eq!(error.code, "extension.notFound");

    rig.add("one").await;
    let error = rig
        .engine
        .add_remote(EXT, config.clone(), None)
        .await
        .unwrap_err();
    assert_eq!(error.code, "sync.notARemote");

    rig.engine.set_enabled(EXT, false).await.unwrap();
    let error = rig.engine.add_remote(EXT, config, None).await.unwrap_err();
    assert_eq!(error.code, "sync.notARemote");
}

#[tokio::test]
async fn a_config_the_schema_refuses_names_its_fields_and_starts_nothing() {
    let rig = Rig::new().await;
    let (code, data) = code_of(&rig.engine, json!({"token": "x"})).await;
    assert_eq!(code, "sync.invalidRemoteConfig");
    assert_eq!(data, Some(json!({"paths": ["/bucket"]})));
    assert_eq!(rig.sidecar.spawns.load(Ordering::SeqCst), 0);
    assert!(rig.engine.remotes().await.unwrap().is_empty());
    assert!(accounts(&rig).is_empty());
}

#[tokio::test]
async fn a_config_the_sidecar_refuses_leaves_no_row_and_no_secret() {
    let rig = Rig::new().await;
    rig.sidecar.store.state().invalid = Some(vec!["/bucket".into()]);
    let (code, data) = code_of(&rig.engine, json!({"bucket": "b", "token": SECRET})).await;
    assert_eq!(code, "sync.invalidRemoteConfig");
    assert_eq!(data, Some(json!({"paths": ["/bucket"]})));
    assert!(rig.engine.remotes().await.unwrap().is_empty());
    assert!(accounts(&rig).is_empty());
    let status = rig.engine.sync_status().await.unwrap();
    assert!(status.remotes.is_empty());
    // The process went with its only instance.
    assert!(!rig.engine.shared().sidecars.is_running(EXT));
}

#[tokio::test]
async fn secrets_go_to_the_keychain_and_nowhere_else() {
    let rig = Rig::new().await;
    let mut events = rig.engine.subscribe();
    let dto = rig.add("b").await;

    assert_eq!(dto.secrets_set, ["/token"]);
    assert!(dto.secret_store_available);
    assert_eq!(dto.config, json!({"bucket": "b"}));
    assert_eq!(dto.name, "Vault");
    assert_eq!(dto.datasets, Dataset::SELECTABLE);
    let account = format!("/remotes/{}/token", dto.remote_id);
    assert_eq!(accounts(&rig), std::slice::from_ref(&account));
    assert_eq!(
        rig.secrets.get(SERVICE, &account).unwrap().as_deref(),
        Some(SECRET)
    );

    let configure = rig.sidecar.store.requests_of("configure");
    assert_eq!(configure[0]["secrets"], json!({"/token": SECRET}));
    assert_eq!(configure[0]["config"], json!({"bucket": "b"}));

    let shown = serde_json::to_string(&rig.engine.sync_status().await.unwrap()).unwrap();
    assert!(!shown.contains(SECRET) && shown.contains(&dto.remote_id));
    let remotes = serde_json::to_string(&rig.engine.remotes().await.unwrap()).unwrap();
    assert!(!remotes.contains(SECRET));
    let raw = fs::read(rig.bed.path("data/records.db")).unwrap();
    assert!(!raw.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()));
    let log = rig
        .engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    assert!(!format!("{log:?}").contains(SECRET));
    rig.engine.shutdown().await;
    while let Ok(event) = events.try_recv() {
        assert!(!format!("{event:?}").contains(SECRET));
    }
}

#[tokio::test]
async fn an_instance_that_needs_authorizing_is_a_normal_result() {
    let rig = Rig::new().await;
    rig.sidecar.store.state().default_status =
        json!({"state": "authRequired", "code": "remote.auth-required", "action": "authorize"});
    let dto = rig.add("b").await;
    assert_eq!(dto.status.state, RemoteState::AuthRequired);
    assert_eq!(dto.status.code.as_deref(), Some("remote.auth-required"));
}

#[tokio::test]
async fn updating_follows_the_secret_rules_and_a_refusal_keeps_the_old_config() {
    let rig = Rig::new().await;
    let id = rig.add("b").await.remote_id;

    let dto = rig
        .engine
        .update_remote(&id, json!({"bucket": "b2"}))
        .await
        .unwrap();
    assert_eq!(dto.config, json!({"bucket": "b2"}));
    assert_eq!(dto.secrets_set, ["/token"]);
    let last = rig.sidecar.store.requests_of("configure").pop().unwrap();
    assert_eq!(last["secrets"], json!({"/token": SECRET}));

    rig.sidecar.store.state().invalid = Some(vec!["/bucket".into()]);
    let error = rig
        .engine
        .update_remote(&id, json!({"bucket": "b3", "token": null}))
        .await;
    let error = error.unwrap_err();
    assert_eq!(error.code, "sync.invalidRemoteConfig");
    let kept = rig.engine.remotes().await.unwrap().remove(0);
    assert_eq!(
        (kept.config, kept.secrets_set),
        (json!({"bucket": "b2"}), vec!["/token".to_owned()])
    );

    rig.sidecar.store.state().invalid = None;
    let dto = rig
        .engine
        .update_remote(&id, json!({"bucket": "b2", "token": null}))
        .await
        .unwrap();
    assert!(dto.secrets_set.is_empty());
    assert!(accounts(&rig).is_empty());

    let missing = rig
        .engine
        .update_remote("nope", json!({}))
        .await
        .unwrap_err();
    assert_eq!(missing.code, "sync.remoteNotFound");
}

#[tokio::test]
async fn names_and_datasets_are_checked_and_each_change_is_announced() {
    let rig = Rig::with(|m| m["remote"]["datasets"] = json!(["library", "saves"])).await;
    let id = rig.add("b").await.remote_id;
    assert_eq!(
        rig.engine.remotes().await.unwrap()[0].datasets,
        [Dataset::Library, Dataset::Saves]
    );
    let mut events = rig.engine.subscribe();

    let dto = rig.engine.rename_remote(&id, "  Home  ").await.unwrap();
    assert_eq!(dto.name, "Home");
    until(&mut events, |e| matches!(e, EngineEvent::RemotesChanged)).await;
    let error = rig.engine.rename_remote(&id, " ").await.unwrap_err();
    assert_eq!(
        (error.code, error.data),
        (
            "sync.invalidRemoteConfig",
            Some(json!({"paths": ["/name"]}))
        )
    );

    let dto = rig
        .engine
        .set_remote_datasets(&id, vec![Dataset::Saves])
        .await
        .unwrap();
    assert_eq!(dto.datasets, [Dataset::Saves]);
    until(&mut events, |e| matches!(e, EngineEvent::RemotesChanged)).await;
    for bad in [vec![], vec![Dataset::History]] {
        let error = rig.engine.set_remote_datasets(&id, bad).await.unwrap_err();
        assert_eq!(error.data, Some(json!({"paths": ["/datasets"]})));
    }
    let named = rig.engine.rename_remote("nope", "x").await.unwrap_err();
    assert_eq!(named.code, "sync.remoteNotFound");
}

#[tokio::test]
async fn removing_the_last_instance_forgets_it_and_ends_the_process() {
    let rig = Rig::new().await;
    let (a, b) = (rig.add("a").await.remote_id, rig.add("b").await.remote_id);
    assert_eq!(rig.sidecar.spawns.load(Ordering::SeqCst), 1);
    let mut events = rig.engine.subscribe();

    rig.engine.remove_remote(&a).await.unwrap();
    until(&mut events, |e| matches!(e, EngineEvent::RemotesChanged)).await;
    assert_eq!(
        rig.sidecar.store.requests_of("forget"),
        [json!({"remoteId": a})]
    );
    assert!(rig.engine.shared().sidecars.is_running(EXT));
    assert_eq!(accounts(&rig).len(), 1);

    rig.engine.remove_remote(&b).await.unwrap();
    assert!(rig.engine.remotes().await.unwrap().is_empty());
    assert!(accounts(&rig).is_empty());
    assert!(!rig.engine.shared().sidecars.is_running(EXT));
    let again = rig.engine.remove_remote(&b).await.unwrap_err();
    assert_eq!(again.code, "sync.remoteNotFound");
    assert_eq!(
        rig.engine.sync_status().await.unwrap().state,
        crate::SyncStatusState::Disabled
    );
}

#[path = "remote_datasets_tests.rs"]
mod datasets;
