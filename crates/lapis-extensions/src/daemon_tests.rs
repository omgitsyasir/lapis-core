//! Handshake and supervision of a daemon: protocol check, backoff, crash loop.

use std::ffi::OsString;
use std::time::Duration;

use serde_json::json;
use tokio::time::{Instant, advance};

use super::support::*;
use super::*;

#[tokio::test(start_paused = true)]
async fn the_handshake_runs_initialize_then_the_hooks_before_running() {
    let mut bed = bed();
    let mut remote = bed.remotes.recv().await.unwrap();

    let init = remote.read().await.unwrap();
    assert_eq!(init["method"], "initialize");
    assert_eq!(
        init["params"],
        json!({"protocolVersion": 1, "kind": "Remote", "deviceId": "dev", "engineVersion": "0.1.0",
               "remoteIds": ["r1"], "hostParams": {"k": "sentinel-host-value"}})
    );
    assert_eq!(bed.daemon.state(), DaemonState::Starting);
    remote
        .send(&answer(&init["id"], json!({"protocolVersion": 1})))
        .await;
    let configure = remote.read().await.unwrap();
    assert_eq!(configure["params"], json!({"remoteId": "r1"}));
    assert_ne!(bed.daemon.state(), DaemonState::Running);

    remote.send(&answer(&configure["id"], json!({}))).await;
    until(&bed.daemon, DaemonState::Running).await;

    assert_eq!(events(&bed), ["Starting:0", "ready", "Running:0"]);
    assert!(bed.host.is_running("Far"));
    assert!(bed.daemon.data_dir().is_some());
    let specs = bed.runner.specs.lock().unwrap();
    let kind = specs[0]
        .env
        .iter()
        .find(|(name, _)| name == "LAPIS_EXTENSION_KIND")
        .unwrap();
    assert_eq!(kind.1, OsString::from("Remote"));
}

#[tokio::test(start_paused = true)]
async fn init_params_never_show_host_params_in_debug() {
    let bed = bed();
    let shown = format!("{:?}", bed.hooks.init_params());
    assert!(!shown.contains("sentinel-host-value"), "{shown}");
}

#[tokio::test(start_paused = true)]
async fn another_protocol_fails_for_good_without_a_restart_loop() {
    let mut bed = bed();
    let mut remote = bed.remotes.recv().await.unwrap();
    let init = remote.read().await.unwrap();

    remote
        .send(&answer(&init["id"], json!({"protocolVersion": 2})))
        .await;
    until(&bed.daemon, DaemonState::Failed).await;

    assert!(remote.was_killed());
    assert_eq!(
        bed.hooks.reasons.lock().unwrap().last(),
        Some(&DaemonReason::ProtocolMismatch { found: 2 })
    );
    advance(Duration::from_secs(3600)).await;
    assert_eq!(bed.runner.specs.lock().unwrap().len(), 1);
    assert_eq!(
        bed.daemon.call("status", json!({})).await,
        Err(CallError::NotRunning)
    );
}

#[tokio::test(start_paused = true)]
async fn a_crash_backs_off_for_1_then_2_seconds_and_ten_minutes_up_reset_it() {
    let mut bed = bed();
    let first = running(&mut bed).await;
    crash(&first);
    until(&bed.daemon, DaemonState::Backoff).await;
    let spawned = |bed: &Bed| bed.runner.specs.lock().unwrap().len();
    assert_eq!(spawned(&bed), 1);

    advance(Duration::from_millis(900)).await;
    assert_eq!(spawned(&bed), 1);
    let second = running(&mut bed).await;
    assert_eq!(spawned(&bed), 2);

    crash(&second);
    until(&bed.daemon, DaemonState::Backoff).await;
    advance(Duration::from_millis(1500)).await;
    assert_eq!(spawned(&bed), 2);
    let third = running(&mut bed).await;
    assert_eq!(spawned(&bed), 3);

    advance(Duration::from_secs(601)).await;
    let before = Instant::now();
    crash(&third);
    until(&bed.daemon, DaemonState::Backoff).await;
    let fourth = running(&mut bed).await;
    assert!(Instant::now() - before < Duration::from_millis(1500));
    assert_eq!(bed.daemon.restarts(), 3);
    drop(fourth);
}

#[tokio::test(start_paused = true)]
async fn five_exits_within_ten_minutes_are_a_crash_loop_until_restarted() {
    let mut bed = bed();
    for _ in 0..4 {
        let remote = running(&mut bed).await;
        crash(&remote);
        until(&bed.daemon, DaemonState::Backoff).await;
    }
    let last = running(&mut bed).await;
    crash(&last);
    until(&bed.daemon, DaemonState::Failed).await;
    assert!(matches!(
        bed.hooks.reasons.lock().unwrap().last(),
        Some(DaemonReason::CrashLoop(_))
    ));

    advance(Duration::from_secs(3600)).await;
    assert_eq!(bed.runner.specs.lock().unwrap().len(), 5);

    bed.daemon.restart();
    let again = running(&mut bed).await;
    assert_eq!(bed.runner.specs.lock().unwrap().len(), 6);
    drop(again);
}
