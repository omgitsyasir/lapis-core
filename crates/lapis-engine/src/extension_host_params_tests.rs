use std::fs;

use std::sync::Arc;

use lapis_domain::DiagnosticFilter;
use lapis_extensions::MemorySecretStore;
use serde_json::{Map, Value, json};

use crate::test_remote::{EXT, Rig, SECRET};
use crate::test_service::{FakeServiceSidecar, Rig as ServiceRig, SVC, install_service};
use crate::test_support::{Bed, wait_until};
use crate::{DaemonState, EngineEvent};

const SENTINEL: &str = "sentinel-host-value-4711";

fn params() -> Map<String, Value> {
    let value = json!({"oauthClients": {
        "providerA": {"clientId": "abc"},
        "providerB": {"clientId": "def", "clientSecret": SENTINEL}
    }});
    value.as_object().unwrap().clone()
}

#[tokio::test]
async fn host_params_reach_initialize_and_configure() {
    let rig = Rig::new().await;
    rig.engine
        .set_extension_host_params(EXT, params())
        .await
        .unwrap();
    rig.add("a").await;

    let init = rig.sidecar.store.requests_of("initialize").remove(0);
    assert_eq!(init["hostParams"], Value::Object(params()));
    let configure = rig.sidecar.store.requests_of("configure").remove(0);
    assert_eq!(configure["oauthClients"], params()["oauthClients"]);
    assert_eq!(configure["config"], json!({"bucket": "a"}));
}

#[tokio::test]
async fn a_change_while_running_notifies_and_configures_again_without_a_restart() {
    let rig = Rig::new().await;
    rig.add("a").await;
    let mut events = rig.engine.subscribe();

    rig.engine
        .set_extension_host_params(EXT.to_lowercase().as_str(), params())
        .await
        .unwrap();

    let notes = rig.sidecar.store.notes_of("hostParamsChanged");
    assert_eq!(notes, [json!({"hostParams": params()})]);
    let again = rig.sidecar.store.requests_of("configure").pop().unwrap();
    assert_eq!(again["oauthClients"], params()["oauthClients"]);
    assert_eq!(
        rig.sidecar.spawns.load(std::sync::atomic::Ordering::SeqCst),
        1
    );
    while let Ok(event) = events.try_recv() {
        assert!(
            !matches!(event, EngineEvent::ExtensionProcessChanged { state, .. } if state != DaemonState::Running)
        );
    }
    assert_eq!(
        rig.engine.shared().remotes.daemon(EXT).unwrap().restarts(),
        0
    );

    // Replaced whole: a later call with nothing leaves nothing.
    rig.engine
        .set_extension_host_params(EXT, Map::new())
        .await
        .unwrap();
    assert_eq!(
        rig.sidecar.store.notes_of("hostParamsChanged").pop(),
        Some(json!({"hostParams": {}}))
    );
}

#[tokio::test]
async fn reserved_names_and_invalid_ids_are_refused() {
    let rig = Rig::new().await;
    let given = json!({"remoteId": "x", "secrets": 1, "language": "en", "fine": 2});
    let error = rig
        .engine
        .set_extension_host_params(EXT, given.as_object().unwrap().clone())
        .await
        .unwrap_err();
    assert_eq!(error.code, "sync.invalidRemoteConfig");
    assert_eq!(
        error.data,
        Some(json!({"paths": ["/remoteId", "/secrets", "/language"]}))
    );
    let only = json!({"language": "en"});
    let error = rig
        .engine
        .set_extension_host_params(EXT, only.as_object().unwrap().clone())
        .await
        .unwrap_err();
    assert_eq!(error.data, Some(json!({"paths": ["/language"]})));
    for id in ["", "not an id", "../up", ".hidden", "trailing."] {
        let error = rig
            .engine
            .set_extension_host_params(id, Map::new())
            .await
            .unwrap_err();
        assert_eq!(error.code, "extension.notFound", "{id}");
    }
}

#[tokio::test]
async fn a_valid_id_that_is_not_installed_is_accepted() {
    let rig = Rig::new().await;

    rig.engine
        .set_extension_host_params("Nothing", params())
        .await
        .unwrap();

    let held = rig.engine.shared().remotes.host_params.get("nothing");
    assert_eq!(held, params());
}

#[tokio::test]
async fn params_set_before_install_reach_a_service_installed_afterwards() {
    let bed = Bed::new();
    let sidecar = Arc::new(FakeServiceSidecar::default());
    let secrets = Arc::new(MemorySecretStore::default());
    let engine = ServiceRig::open(&bed, &sidecar, &secrets).await;
    engine
        .set_extension_host_params(SVC, params())
        .await
        .unwrap();
    assert_eq!(sidecar.spawned(), 0);

    install_service(&bed, |_| {});
    engine.reload().await.unwrap();
    engine.set_enabled(SVC, true).await.unwrap();

    wait_until(|| !sidecar.params_of("initialize").is_empty()).await;
    let init = sidecar.params_of("initialize").remove(0);
    assert_eq!(init["hostParams"], Value::Object(params()));
    engine.shutdown().await;
}

#[tokio::test]
async fn nothing_of_the_params_reaches_the_store_the_log_events_or_errors() {
    let rig = Rig::new().await;
    let mut events = rig.engine.subscribe();
    rig.engine
        .set_extension_host_params(EXT, params())
        .await
        .unwrap();
    let id = rig.add("a").await.remote_id;
    // A careless sidecar that echoes both.
    let echo = format!("failed with {SENTINEL} and {SECRET}");
    rig.sidecar.store.fail("pullOps", "remote.failed", &echo);
    let error = rig.engine.sync_now(Some(&id)).await.unwrap_err();
    rig.sidecar.say_err(&format!("log {SENTINEL}"));
    rig.engine
        .set_extension_host_params(EXT, params())
        .await
        .unwrap();

    let shown = format!(
        "{error:?} {:?} {:?}",
        rig.engine.remotes().await.unwrap(),
        rig.engine.sync_status().await.unwrap()
    );
    assert!(!shown.contains(SENTINEL) && !shown.contains(SECRET));
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let log = rig
        .engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    assert!(!format!("{log:?}").contains(SENTINEL));
    while let Ok(event) = events.try_recv() {
        assert!(!format!("{event:?}").contains(SENTINEL));
    }
    rig.engine.shutdown().await;
    let raw = fs::read(rig.bed.path("data/records.db")).unwrap();
    assert!(
        !raw.windows(SENTINEL.len())
            .any(|w| w == SENTINEL.as_bytes())
    );
    wait_until(|| rig.engine.shared().remotes.host_params.get(EXT).is_empty()).await;
}
