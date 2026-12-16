use std::ffi::OsString;
use std::fs;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::json;

use crate::test_remote::{EXT, Rig};
use crate::test_support::{until, wait_until};
use crate::{DaemonState, EngineEvent};

fn is_state(event: &EngineEvent, wanted: DaemonState) -> bool {
    matches!(event, EngineEvent::ExtensionProcessChanged { state, .. } if *state == wanted)
}

fn spawns(rig: &Rig) -> usize {
    rig.sidecar.spawns.load(Ordering::SeqCst)
}

#[tokio::test]
async fn a_process_runs_only_with_an_instance_and_is_told_everything_first() {
    let rig = Rig::new().await;
    assert_eq!(spawns(&rig), 0);
    let first = rig.add("a").await.remote_id;
    let second = rig.add("b").await.remote_id;
    assert_eq!(spawns(&rig), 1);

    let methods = rig.sidecar.store.methods();
    assert_eq!(&methods[..3], ["initialize", "configure", "status"]);
    let init = rig.sidecar.store.requests_of("initialize").remove(0);
    assert_eq!(init["protocolVersion"], 1);
    assert_eq!(init["kind"], "Remote");
    assert_eq!(init["remoteIds"], json!([first]));
    assert_eq!(init["hostParams"], json!({}));
    assert!(init["deviceId"].is_string() && init["engineVersion"].is_string());
    let configured = rig.sidecar.store.requests_of("configure");
    assert_eq!(configured[1]["remoteId"], json!(second));
    let specs = rig.sidecar.specs.lock().unwrap();
    let kind = specs[0]
        .env
        .iter()
        .find(|(name, _)| name == "LAPIS_EXTENSION_KIND");
    assert_eq!(kind.unwrap().1, OsString::from("Remote"));
}

#[tokio::test]
async fn a_restart_initializes_with_every_instance_and_configures_each_before_other_calls() {
    let rig = Rig::new().await;
    let ids = [rig.add("a").await.remote_id, rig.add("b").await.remote_id];
    rig.sidecar.crash();
    wait_until(|| spawns(&rig) == 2).await;
    wait_until(|| rig.sidecar.store.requests_of("configure").len() == 4).await;

    let methods = rig.sidecar.store.methods();
    let again = methods.iter().rposition(|m| m == "initialize").unwrap();
    assert_eq!(
        &methods[again..again + 3],
        ["initialize", "configure", "configure"]
    );
    let init = rig.sidecar.store.requests_of("initialize").pop().unwrap();
    assert_eq!(init["remoteIds"], json!(ids));
}

#[tokio::test]
async fn a_change_of_the_extensions_config_restarts_the_process() {
    let schema = json!({"type": "object", "properties": {"region": {"type": "string"}}});
    let rig = Rig::with(|m| m["configSchema"] = schema).await;
    rig.add("a").await;
    rig.engine
        .set_extension_config(EXT, json!({"region": "north"}))
        .await
        .unwrap();
    wait_until(|| spawns(&rig) == 2).await;
    wait_until(|| rig.sidecar.store.requests_of("configure").len() == 2).await;
    assert_eq!(rig.sidecar.store.requests_of("initialize").len(), 2);
}

#[tokio::test]
async fn disabling_stops_the_process_and_the_statuses_say_why() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    rig.engine.set_enabled(EXT, false).await.unwrap();

    assert!(rig.sidecar.exited());
    assert!(!rig.engine.shared().sidecars.is_running(EXT));
    let status = rig.engine.remotes().await.unwrap().remove(0).status;
    assert_eq!(status.code.as_deref(), Some("extension.disabled"));
    assert!(rig.engine.shared().sync.transport(&id).is_none());

    rig.engine.set_enabled(EXT, true).await.unwrap();
    wait_until(|| spawns(&rig) == 2).await;
    let inner = rig.engine.shared();
    wait_until(|| inner.sync.transport(&id).is_some()).await;
}

#[tokio::test]
async fn a_crash_backs_off_then_runs_again_and_configures_again() {
    let rig = Rig::new().await;
    rig.add("a").await;
    let mut events = rig.engine.subscribe();
    rig.sidecar.crash();

    until(&mut events, |e| is_state(e, DaemonState::Backoff)).await;
    until(&mut events, |e| is_state(e, DaemonState::Running)).await;
    assert_eq!(rig.sidecar.store.requests_of("configure").len(), 2);
    let status = rig.engine.remotes().await.unwrap().remove(0).status;
    assert_eq!(status.code, None);
}

#[tokio::test]
async fn another_protocol_fails_for_good_with_its_code_and_no_restart_loop() {
    let rig = Rig::new().await;
    rig.add("a").await;
    let mut events = rig.engine.subscribe();
    rig.sidecar.store.state().protocol = 2;
    rig.sidecar.crash();

    let seen = until(&mut events, |e| is_state(e, DaemonState::Failed)).await;
    let Some(EngineEvent::ExtensionProcessChanged { message, .. }) = seen.last() else {
        panic!("no event");
    };
    assert!(
        message
            .as_deref()
            .unwrap()
            .starts_with("extension.protocolMismatch")
    );
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(spawns(&rig), 2);
    let status = rig.engine.remotes().await.unwrap().remove(0).status;
    assert_eq!(status.code.as_deref(), Some("extension.protocolMismatch"));
}

#[tokio::test(start_paused = true)]
async fn five_exits_in_ten_minutes_are_a_crash_loop_with_a_diagnostic() {
    let rig = Rig::new().await;
    rig.add("a").await;
    let mut events = rig.engine.subscribe();
    // The warning is recorded on its own task: it may come before or after `Failed`.
    let mut warnings = rig.engine.subscribe();
    rig.sidecar.store.state().crash_on = Some("configure".into());
    rig.sidecar.crash();

    let seen = until(&mut events, |e| is_state(e, DaemonState::Failed)).await;
    assert!(matches!(
        seen.last(),
        Some(EngineEvent::ExtensionProcessChanged { restarts: 4, .. })
    ));
    wait_until(|| spawns(&rig) == 5).await;
    until(&mut warnings, |e| {
        matches!(e, EngineEvent::Diagnostic { diagnostic } if diagnostic.code == "extension.crashLoop")
    })
    .await;
    let status = rig.engine.remotes().await.unwrap().remove(0).status;
    assert_eq!(status.code.as_deref(), Some("extension.crashLoop"));

    // Enabling again starts it anew.
    rig.sidecar.store.state().crash_on = None;
    rig.engine.set_enabled(EXT, true).await.unwrap();
    until(&mut events, |e| is_state(e, DaemonState::Running)).await;
}

#[tokio::test]
async fn staging_is_emptied_at_every_start_and_the_engine_shutdown_ends_the_process() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    let up = rig
        .bed
        .path(&format!("data/extension-data/vault/.lapis/staging/{id}/up"));
    assert!(up.is_dir());
    fs::write(up.join("leftover"), "x").unwrap();
    rig.sidecar.crash();
    wait_until(|| spawns(&rig) == 2).await;
    wait_until(|| !up.join("leftover").exists()).await;

    let mut events = rig.engine.subscribe();
    rig.engine.shutdown().await;
    assert!(rig.sidecar.exited());
    let seen = until(&mut events, |e| matches!(e, EngineEvent::ShutDown)).await;
    assert!(seen.iter().any(|e| is_state(e, DaemonState::Stopped)));
}
