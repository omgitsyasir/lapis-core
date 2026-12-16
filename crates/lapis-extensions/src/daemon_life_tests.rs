//! A running daemon: stop, restart, calls, sidecar requests, notifications, failures.

use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::json;
use tokio::time::{Instant, sleep};

use super::support::*;
use super::*;

#[tokio::test(start_paused = true)]
async fn stop_sends_shutdown_and_kills_the_tree_after_ten_seconds() {
    let mut bed = bed();
    let mut remote = running(&mut bed).await;
    let daemon = Arc::clone(&bed.daemon);
    let call = tokio::spawn(async move { daemon.call("status", json!({"remoteId": "r1"})).await });
    assert_eq!(remote.read().await.unwrap()["method"], "status");

    let started = Instant::now();
    let daemon = Arc::clone(&bed.daemon);
    let stop = tokio::spawn(async move {
        daemon.stop().await;
        started.elapsed()
    });
    let shutdown = remote.read().await.unwrap();
    assert_eq!(shutdown, json!({"jsonrpc": "2.0", "method": "shutdown"}));
    assert!(!remote.was_killed());

    let waited = stop.await.unwrap();
    assert!(
        waited >= Duration::from_secs(10) && waited < Duration::from_secs(11),
        "{waited:?}"
    );
    assert!(remote.was_killed());
    assert_eq!(call.await.unwrap(), Err(CallError::NotRunning));
    assert_eq!(bed.daemon.state(), DaemonState::Stopped);
    assert!(!bed.host.is_running("Far"));
}

#[tokio::test(start_paused = true)]
async fn a_process_that_leaves_after_shutdown_is_not_waited_for() {
    let mut bed = bed();
    let mut remote = running(&mut bed).await;
    let started = Instant::now();
    let daemon = Arc::clone(&bed.daemon);
    let stop = tokio::spawn(async move { daemon.stop().await });

    assert_eq!(remote.read().await.unwrap()["method"], "shutdown");
    crash(&remote);
    stop.await.unwrap();

    assert!(started.elapsed() < Duration::from_secs(1));
}

#[tokio::test(start_paused = true)]
async fn restart_runs_initialize_and_the_hooks_again_without_counting_as_a_crash() {
    let mut bed = bed();
    let mut first = running(&mut bed).await;

    bed.daemon.restart();
    assert_eq!(first.read().await.unwrap()["method"], "shutdown");
    crash(&first);
    let second = running(&mut bed).await;

    assert_eq!(bed.daemon.restarts(), 1);
    assert_eq!(bed.runner.specs.lock().unwrap().len(), 2);
    let ready = events(&bed).iter().filter(|e| *e == "ready").count();
    assert_eq!(ready, 2);
    drop(second);
}

#[tokio::test(start_paused = true)]
async fn calls_during_backoff_wait_and_succeed_after_the_restart() {
    let mut bed = bed();
    let first = running(&mut bed).await;
    crash(&first);
    until(&bed.daemon, DaemonState::Backoff).await;

    let daemon = &bed.daemon;
    let waiting = daemon.call("status", json!({"remoteId": "r1"}));
    tokio::pin!(waiting);
    tokio::select! { _ = &mut waiting => panic!("answered early"), () = sleep(Duration::from_millis(500)) => {} }
    let mut second = bed.remotes.recv().await.unwrap();
    let serve = async {
        accept(&mut second).await;
        let request = second.read().await.unwrap();
        assert_eq!(request["method"], "status");
        second
            .send(&answer(&request["id"], json!({"state": "ok"})))
            .await;
    };
    let (result, ()) = tokio::join!(waiting, serve);

    assert_eq!(result, Ok(json!({"state": "ok"})));
}

#[tokio::test(start_paused = true)]
async fn a_request_from_the_sidecar_is_refused_and_the_process_keeps_running() {
    let mut bed = bed();
    let mut remote = running(&mut bed).await;

    remote
        .send(r#"{"jsonrpc":"2.0","id":7,"method":"x.ask","params":{}}"#)
        .await;
    let refusal = remote.read().await.unwrap();
    assert_eq!(refusal["error"]["code"], -32601);
    assert_eq!(refusal["id"], 7);

    assert_eq!(bed.daemon.state(), DaemonState::Running);
    let call = bed.daemon.call("status", json!({}));
    let serve = async {
        let request = remote.read().await.unwrap();
        remote
            .send(&answer(&request["id"], json!({"state": "ok"})))
            .await;
    };
    let (result, ()) = tokio::join!(call, serve);
    assert_eq!(result, Ok(json!({"state": "ok"})));
    assert_eq!(bed.runner.specs.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_sidecar_that_breaks_the_protocol_is_killed_and_started_again() {
    let mut bed = bed();
    let mut remote = running(&mut bed).await;

    remote.send("this is not json").await;
    until(&bed.daemon, DaemonState::Backoff).await;

    assert!(remote.was_killed());
    assert!(matches!(
        bed.hooks.reasons.lock().unwrap().last(),
        Some(DaemonReason::ProtocolBroken(_))
    ));
    let again = running(&mut bed).await;
    drop(again);
}

#[tokio::test(start_paused = true)]
async fn notifications_and_stderr_reach_the_hooks_and_host_params_changes_never_restart() {
    let mut bed = bed();
    let mut remote = running(&mut bed).await;

    remote
        .send(r#"{"jsonrpc":"2.0","method":"remoteChanged","params":{"remoteId":"r1"}}"#)
        .await;
    tokio::io::AsyncWriteExt::write_all(&mut remote.stderr, b"hello\n")
        .await
        .unwrap();
    assert!(
        bed.daemon
            .notify("hostParamsChanged", &json!({"hostParams": {"a": 1}}))
    );
    let note = remote.read().await.unwrap();
    assert_eq!(note["method"], "hostParamsChanged");
    sleep(Duration::from_millis(10)).await;

    assert_eq!(bed.hooks.notes.lock().unwrap().len(), 1);
    assert_eq!(bed.hooks.log.lock().unwrap().as_slice(), ["hello"]);
    assert_eq!(bed.daemon.restarts(), 0);
    assert_eq!(bed.runner.specs.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_failing_on_ready_starts_over_with_backoff() {
    let mut bed = bed();
    bed.hooks.fail_ready.store(true, Ordering::SeqCst);
    let mut remote = bed.remotes.recv().await.unwrap();
    accept(&mut remote).await;
    until(&bed.daemon, DaemonState::Backoff).await;

    assert!(remote.was_killed());
    assert!(matches!(
        bed.hooks.reasons.lock().unwrap().last(),
        Some(DaemonReason::NotReady(_))
    ));
}
