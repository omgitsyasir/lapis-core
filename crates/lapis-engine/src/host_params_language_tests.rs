//! `language` in `hostParams` of Remote and Service processes, and its changes.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use lapis_domain::{DiagnosticFilter, host_language_key};
use lapis_extensions::{MemorySecretStore, SidecarProcess, SidecarRunner, SpawnError, SpawnSpec};
use serde_json::{Map, Value, json};

use crate::LapisEngine;
use crate::test_remote::{EXT, FakeRemoteSidecar, SECRET, install_vault, run_for, run_until};
use crate::test_service::{FakeServiceSidecar, SVC, install_service};
use crate::test_support::Bed;

const SENTINEL: &str = "sentinel-host-value-4711";

/// Starts the process of `Relay` from the service fake and every other from the Remote's.
#[derive(Debug)]
struct Both {
    remote: Arc<FakeRemoteSidecar>,
    service: Arc<FakeServiceSidecar>,
}

impl SidecarRunner for Both {
    fn spawn(&self, spec: SpawnSpec) -> Result<Box<dyn SidecarProcess>, SpawnError> {
        match spec.program.to_string_lossy().contains(SVC) {
            true => self.service.spawn(spec),
            false => self.remote.spawn(spec),
        }
    }
}

struct Rig {
    _bed: Bed,
    engine: LapisEngine,
    remote: Arc<FakeRemoteSidecar>,
    service: Arc<FakeServiceSidecar>,
}

fn members() -> Map<String, Value> {
    let value =
        json!({"oauthClients": {"providerA": {"clientId": "abc", "clientSecret": SENTINEL}}});
    value.as_object().unwrap().clone()
}

/// An engine with one `Remote` instance and one `Service`, both running. `language` is
/// stored before the open.
async fn rig(language: Option<&str>) -> Rig {
    let bed = Bed::new();
    install_vault(&bed, |_| {});
    install_service(&bed, |_| {});
    if let Some(tag) = language {
        let stored = tag.to_owned();
        bed.store()
            .set_setting(&host_language_key(), &stored)
            .unwrap();
    }
    let remote = Arc::new(FakeRemoteSidecar::default());
    let service = Arc::new(FakeServiceSidecar::default());
    let mut config = bed.config();
    config.sidecar_runner = Arc::new(Both {
        remote: Arc::clone(&remote),
        service: Arc::clone(&service),
    });
    config.secret_store = Arc::new(MemorySecretStore::default());
    let engine = LapisEngine::open(config).await.unwrap().0;
    engine
        .set_extension_host_params(EXT, members())
        .await
        .unwrap();
    engine.set_enabled(EXT, true).await.unwrap();
    engine.set_enabled(SVC, true).await.unwrap();
    let config = json!({"bucket": "a", "token": SECRET});
    engine.add_remote(EXT, config, None).await.unwrap();
    let rig = Rig {
        _bed: bed,
        engine,
        remote,
        service,
    };
    run_until(Duration::from_secs(60), || async {
        rig.remote.spawns.load(Ordering::SeqCst) == 1
            && !rig.remote.store.requests_of("initialize").is_empty()
            && !rig.service.params_of("initialize").is_empty()
    })
    .await;
    rig
}

fn remote_init(rig: &Rig) -> Value {
    rig.remote.store.requests_of("initialize").remove(0)["hostParams"].clone()
}

fn service_init(rig: &Rig) -> Value {
    rig.service.params_of("initialize").remove(0)["hostParams"].clone()
}

fn remote_changes(rig: &Rig) -> Vec<Value> {
    rig.remote.store.notes_of("hostParamsChanged")
}

fn service_changes(rig: &Rig) -> Vec<Value> {
    rig.service.params_of("hostParamsChanged")
}

#[tokio::test(start_paused = true)]
async fn initialize_carries_the_language_beside_the_hosts_members() {
    let rig = rig(Some("en-US")).await;

    let mut expected = members();
    expected.insert("language".to_owned(), json!("en-US"));
    assert_eq!(remote_init(&rig), Value::Object(expected.clone()));
    // A Service has no host members unless the host set them for it.
    assert_eq!(service_init(&rig), json!({"language": "en-US"}));
    assert_eq!(rig.remote.spawns.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn without_a_language_the_member_is_absent() {
    let rig = rig(None).await;

    assert_eq!(remote_init(&rig), Value::Object(members()));
    assert_eq!(service_init(&rig), json!({}));
}

#[tokio::test(start_paused = true)]
async fn a_new_language_is_sent_once_to_each_running_process_without_a_restart() {
    let rig = rig(Some("en-US")).await;
    let configures = rig.remote.store.requests_of("configure").len();

    rig.engine.set_host_language("de").await.unwrap();
    run_for(Duration::from_secs(1)).await;

    let mut full = members();
    full.insert("language".to_owned(), json!("de"));
    assert_eq!(remote_changes(&rig), [json!({"hostParams": full})]);
    assert_eq!(
        service_changes(&rig),
        [json!({"hostParams": {"language": "de"}})]
    );
    assert_eq!(rig.remote.spawns.load(Ordering::SeqCst), 1);
    assert_eq!(rig.service.spawned(), 1);
    assert_eq!(rig.remote.store.requests_of("configure").len(), configures);
    assert_eq!(
        rig.engine.host_language().await.unwrap().as_deref(),
        Some("de")
    );
}

#[tokio::test(start_paused = true)]
async fn the_same_language_again_sends_nothing() {
    let rig = rig(Some("en-US")).await;

    rig.engine.set_host_language("en-US").await.unwrap();
    run_for(Duration::from_secs(1)).await;

    assert!(remote_changes(&rig).is_empty());
    assert!(service_changes(&rig).is_empty());
    assert_eq!(
        rig.engine.host_language().await.unwrap().as_deref(),
        Some("en-US")
    );
}

#[tokio::test(start_paused = true)]
async fn a_refused_tag_sends_nothing() {
    let rig = rig(Some("en-US")).await;

    assert!(rig.engine.set_host_language("e").await.is_err());
    run_for(Duration::from_secs(1)).await;

    assert!(remote_changes(&rig).is_empty());
    assert!(service_changes(&rig).is_empty());
}

#[tokio::test(start_paused = true)]
async fn configure_and_authorize_never_carry_the_language() {
    let rig = rig(Some("en-US")).await;
    rig.engine
        .set_extension_host_params(EXT, members())
        .await
        .unwrap();
    run_for(Duration::from_secs(1)).await;

    let configures = rig.remote.store.requests_of("configure");
    assert!(configures.len() >= 2);
    for configure in configures {
        assert!(configure.get("language").is_none(), "{configure}");
        assert!(configure.get("oauthClients").is_some());
    }
    for authorize in rig.remote.store.requests_of("authorize") {
        assert!(authorize.get("language").is_none(), "{authorize}");
    }
    // The change itself does carry it.
    let told = remote_changes(&rig).pop().unwrap();
    assert_eq!(told["hostParams"]["language"], "en-US");
}

#[tokio::test(start_paused = true)]
async fn a_log_line_hides_host_values_but_not_the_language_tag() {
    let rig = rig(Some("fr-CA")).await;

    rig.remote
        .say_err(&format!("working in fr-CA with {SENTINEL}"));
    run_for(Duration::from_secs(1)).await;

    let log = rig
        .engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    let line = log
        .iter()
        .find(|d| d.message.contains("working in"))
        .unwrap_or_else(|| panic!("no log line in {log:?}"));
    assert!(line.message.contains("fr-CA"), "{}", line.message);
    assert!(!line.message.contains(SENTINEL));
}

#[tokio::test(start_paused = true)]
async fn concurrent_changes_leave_the_last_message_equal_to_the_stored_state() {
    let rig = rig(Some("en-US")).await;
    let mut other = members();
    other.insert("extra".to_owned(), json!(1));

    let (params, language) = tokio::join!(
        rig.engine.set_extension_host_params(EXT, other.clone()),
        rig.engine.set_host_language("pt-BR"),
    );
    params.unwrap();
    language.unwrap();
    run_for(Duration::from_secs(1)).await;

    let held = rig.engine.shared().remotes.host_params.for_sidecar(EXT);
    let last = remote_changes(&rig).pop().unwrap();
    assert_eq!(last, json!({"hostParams": held}));
    assert_eq!(held["language"], "pt-BR");
    let last = service_changes(&rig).pop().unwrap();
    assert_eq!(last, json!({"hostParams": {"language": "pt-BR"}}));
}
