//! When the process of a `Service` starts, restarts and stops.

use std::ffi::OsString;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use lapis_domain::DiagnosticFilter;
use lapis_extensions::MemorySecretStore;
use serde_json::json;

use crate::test_recorder::Recorder;
use crate::test_remote::{run_for, run_until};
use crate::test_service::{FakeServiceSidecar, Rig, SVC, install_service};
use crate::test_support::{Bed, until, wait_until};
use crate::{DaemonState, EngineEvent};

fn is_state(event: &EngineEvent, wanted: DaemonState) -> bool {
    matches!(event, EngineEvent::ExtensionProcessChanged { state, .. } if *state == wanted)
}

fn initializes(rig: &Rig) -> Vec<serde_json::Value> {
    rig.sidecar.params_of("initialize")
}

#[tokio::test]
async fn an_open_service_starts_with_initialize_of_kind_service_and_no_remote_ids() {
    let rig = Rig::new().await;
    wait_until(|| !initializes(&rig).is_empty()).await;
    let init = initializes(&rig).remove(0);
    assert_eq!(init["protocolVersion"], 1);
    assert_eq!(init["kind"], "Service");
    assert!(init["deviceId"].is_string() && init["engineVersion"].is_string());
    assert!(init.get("remoteIds").is_none());
    assert_eq!(init["hostParams"], json!({}));
    let specs = rig.sidecar.specs.lock().unwrap();
    let kind = specs[0]
        .env
        .iter()
        .find(|(n, _)| n == "LAPIS_EXTENSION_KIND");
    assert_eq!(kind.unwrap().1, OsString::from("Service"));
    // Nothing is asked of it after `initialize`.
    drop(specs);
    assert_eq!(rig.sidecar.methods(), ["initialize"]);
}

#[tokio::test]
async fn an_enabled_service_starts_when_the_engine_opens_and_a_disabled_one_does_not() {
    let rig = Rig::new().await;
    wait_until(|| rig.sidecar.spawned() == 1).await;
    rig.engine.shutdown().await;

    let again = Arc::new(FakeServiceSidecar::default());
    let engine = Rig::open(&rig.bed, &again, &rig.secrets).await;
    wait_until(|| again.spawned() == 1).await;
    engine.set_enabled(SVC, false).await.unwrap();
    engine.shutdown().await;

    let off = Arc::new(FakeServiceSidecar::default());
    let engine = Rig::open(&rig.bed, &off, &rig.secrets).await;
    crate::test_remote::settle().await;
    assert_eq!(off.spawned(), 0);
    let error = engine.extension_call(SVC, "x.ping", json!({})).await;
    assert_eq!(error.unwrap_err().code, "extension.disabled");
    assert_eq!(off.spawned(), 0);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_demand_service_starts_with_its_first_call() {
    let rig = Rig::demand().await;
    crate::test_remote::settle().await;
    assert_eq!(rig.sidecar.spawned(), 0);
    rig.call("x.ping", json!({})).await.unwrap();
    assert_eq!(rig.sidecar.spawned(), 1);
    rig.call("x.ping", json!({})).await.unwrap();
    assert_eq!(rig.sidecar.spawned(), 1);
}

#[tokio::test]
async fn a_package_that_cannot_run_is_listed_but_never_started() {
    let bed = Bed::new();
    install_service(&bed, |m| m["schemaVersion"] = json!(1));
    let sidecar = Arc::new(FakeServiceSidecar::default());
    let engine = Rig::open(&bed, &sidecar, &Arc::new(MemorySecretStore::default())).await;
    let overview = engine.extensions().await.unwrap();
    assert_eq!(overview.extensions.len() + overview.errors.len(), 1);
    let error = engine.extension_call(SVC, "x.ping", json!({})).await;
    assert!(
        ["extension.notUsable", "extension.notFound"].contains(&error.unwrap_err().code),
        "a package that fails to load is not called"
    );
    assert_eq!(sidecar.spawned(), 0);
    engine.shutdown().await;
}

#[tokio::test]
async fn disabling_sends_shutdown_and_a_call_then_says_disabled_and_enabling_starts_again() {
    let rig = Rig::new().await;
    wait_until(|| rig.sidecar.spawned() == 1).await;
    let mut events = rig.engine.subscribe();
    rig.engine.set_enabled(SVC, false).await.unwrap();
    until(&mut events, |e| is_state(e, DaemonState::Stopped)).await;
    assert!(rig.sidecar.methods().contains(&"shutdown".to_owned()));
    assert!(rig.sidecar.exited());
    let error = rig.call("x.ping", json!({})).await.unwrap_err();
    assert_eq!(error.code, "extension.disabled");

    rig.engine.set_enabled(SVC, true).await.unwrap();
    wait_until(|| rig.sidecar.spawned() == 2).await;
    rig.call("x.ping", json!({})).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_process_that_ignores_shutdown_is_killed_after_ten_seconds() {
    let rig = Rig::new().await;
    run_until(Duration::from_secs(120), || async { rig.running() }).await;
    rig.sidecar.deaf.store(true, Ordering::SeqCst);
    let recorder = Recorder::new(&rig.engine);
    let engine = rig.engine.clone();
    let off = tokio::spawn(async move { engine.set_enabled(SVC, false).await });
    run_for(Duration::from_secs(5)).await;
    assert!(!rig.sidecar.killed.load(Ordering::SeqCst));
    run_for(Duration::from_secs(7)).await;
    off.await.unwrap().unwrap();
    assert!(rig.sidecar.killed.load(Ordering::SeqCst));
    assert!(recorder.reached(DaemonState::Stopped));
}

#[tokio::test]
async fn a_change_of_the_extensions_config_starts_the_process_over() {
    let schema = json!({"type": "object", "properties": {"region": {"type": "string"}}});
    let rig = Rig::with(|m| m["configSchema"] = schema).await;
    wait_until(|| rig.sidecar.spawned() == 1).await;
    rig.engine
        .set_extension_config(SVC, json!({"region": "north"}))
        .await
        .unwrap();
    wait_until(|| rig.sidecar.spawned() == 2).await;
    wait_until(|| initializes(&rig).len() == 2).await;
    let methods = rig.sidecar.methods();
    let order: Vec<_> = methods.iter().map(String::as_str).collect();
    assert_eq!(order[..3], ["initialize", "shutdown", "initialize"]);
}

#[tokio::test]
async fn replacing_the_package_stops_the_process_and_starts_the_new_version() {
    let rig = Rig::new().await;
    wait_until(|| rig.sidecar.spawned() == 1).await;
    let from = rig.bed.path("data/extensions/Relay/1.0.0");
    let to = rig.bed.path("in/pkg");
    fs::create_dir_all(to.join("bin")).unwrap();
    fs::copy(from.join("bin/tool.exe"), to.join("bin/tool.exe")).unwrap();
    let text = fs::read_to_string(from.join("lapis-extension.json")).unwrap();
    let text = text.replace("\"version\":\"1.0.0\"", "\"version\":\"2.0.0\"");
    fs::write(to.join("lapis-extension.json"), text).unwrap();

    let installed = rig.engine.install_extension_folder(&to).await.unwrap();
    assert_eq!(installed.version, "2.0.0");
    wait_until(|| rig.sidecar.spawned() == 2).await;
    let methods = rig.sidecar.methods();
    assert_eq!(methods[..3], ["initialize", "shutdown", "initialize"]);
    let program = rig.sidecar.specs.lock().unwrap()[1].program.clone();
    assert!(program.to_string_lossy().contains("2.0.0"));
}

#[tokio::test]
async fn uninstalling_stops_the_process() {
    let rig = Rig::new().await;
    wait_until(|| rig.sidecar.spawned() == 1).await;
    let mut events = rig.engine.subscribe();
    rig.engine.uninstall_extension(SVC).await.unwrap();
    until(&mut events, |e| is_state(e, DaemonState::Stopped)).await;
    assert!(rig.sidecar.exited());
}

#[tokio::test]
async fn a_crash_backs_off_then_runs_again() {
    let rig = Rig::new().await;
    wait_until(|| rig.sidecar.spawned() == 1).await;
    let mut events = rig.engine.subscribe();
    rig.sidecar.crash();
    until(&mut events, |e| is_state(e, DaemonState::Backoff)).await;
    until(&mut events, |e| is_state(e, DaemonState::Running)).await;
    assert_eq!(rig.sidecar.spawned(), 2);
    rig.call("x.ping", json!({})).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn five_exits_in_ten_minutes_fail_the_process_until_it_is_enabled_again() {
    let rig = Rig::new().await;
    let recorder = Recorder::new(&rig.engine);
    for start in 1..=5 {
        let up = run_until(Duration::from_secs(60), || async {
            rig.sidecar.spawned() == start
        })
        .await;
        assert!(up, "start {start}");
        rig.sidecar.crash();
    }
    let failed = run_until(Duration::from_secs(60), || async {
        recorder.reached(DaemonState::Failed)
    })
    .await;
    assert!(failed);
    assert_eq!(rig.sidecar.spawned(), 5);
    let diagnostics = rig.engine.diagnostics(DiagnosticFilter::default()).await;
    assert!(
        diagnostics
            .unwrap()
            .iter()
            .any(|d| d.code == "extension.crashLoop")
    );
    let error = rig.call("x.ping", json!({})).await.unwrap_err();
    assert_eq!(error.code, "extension.notRunning");

    rig.engine.set_enabled(SVC, true).await.unwrap();
    let again = run_until(Duration::from_secs(60), || async {
        rig.sidecar.spawned() == 6
    })
    .await;
    assert!(again);
    rig.call("x.ping", json!({})).await.unwrap();
}

#[tokio::test]
async fn another_protocol_fails_for_good_and_a_call_says_so() {
    let rig = Rig::new().await;
    wait_until(|| rig.sidecar.spawned() == 1).await;
    let mut events = rig.engine.subscribe();
    rig.sidecar.protocol.store(2, Ordering::SeqCst);
    rig.sidecar.crash();
    until(&mut events, |e| is_state(e, DaemonState::Failed)).await;
    let error = rig.call("x.ping", json!({})).await.unwrap_err();
    assert_eq!(error.code, "extension.protocolMismatch");
}

#[tokio::test]
async fn closing_the_engine_tells_every_service_to_shut_down_first() {
    let rig = Rig::new().await;
    wait_until(|| rig.sidecar.spawned() == 1).await;
    let mut events = rig.engine.subscribe();
    rig.engine.shutdown().await;
    assert!(rig.sidecar.methods().contains(&"shutdown".to_owned()));
    let seen = until(&mut events, |e| matches!(e, EngineEvent::ShutDown)).await;
    let stopped = seen.iter().position(|e| is_state(e, DaemonState::Stopped));
    assert!(stopped.is_some_and(|at| at < seen.len() - 1));
}
