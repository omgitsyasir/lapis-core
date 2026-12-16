use std::sync::atomic::Ordering;

use lapis_transfers::Progress;
use tokio::io::AsyncWriteExt;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use super::*;
use crate::test_support::{Remote, fake_sidecar};

const RESULT: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"content":{}}}"#;
const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(100);

struct Running {
    remote: Remote,
    task: JoinHandle<Outcome>,
    progress: ProgressReporter,
    cancel: watch::Sender<bool>,
}

/// Starts a session and reads its request.
async fn start(idle_timeout: Duration, cancel_grace: Duration) -> Running {
    let (process, mut remote) = fake_sidecar();
    let progress = ProgressReporter::default();
    let (cancel, signal) = CancelSignal::new();
    let config = SidecarConfig {
        idle_timeout,
        cancel_grace,
        ..SidecarConfig::default()
    };
    let request = b"{\"id\":1,\"method\":\"acquire\"}\n".to_vec();
    let task = tokio::spawn(drive(
        Box::new(process),
        request,
        config,
        progress.clone(),
        signal,
    ));
    assert_eq!(remote.read().await.unwrap()["method"], "acquire");
    Running {
        remote,
        task,
        progress,
        cancel,
    }
}

async fn outcome(task: JoinHandle<Outcome>) -> Outcome {
    timeout(Duration::from_secs(20), task)
        .await
        .expect("timed out")
        .unwrap()
}

async fn fails(task: JoinHandle<Outcome>, code: &str, retryable: bool) -> ProviderError {
    let error = outcome(task).await.unwrap_err();
    assert_eq!((error.code.as_str(), error.retryable), (code, retryable));
    error
}

async fn until_reported(progress: &ProgressReporter, done: impl Fn(&Progress) -> bool) {
    timeout(LONG, async {
        while !done(&progress.snapshot()) {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("never reported");
}

#[tokio::test]
async fn notifications_and_the_result_are_passed_on() {
    let mut s = start(LONG, LONG).await;
    s.remote.stderr.write_all(b"warming up\n").await.unwrap();
    for line in [
        r#"{"jsonrpc":"2.0","method":"progress","params":{"bytesDone":5,"bytesTotal":10,"bytesPerSecond":2.5}}"#,
        r#"{"jsonrpc":"2.0","method":"log","params":{"line":"halfway"}}"#,
        r#"{"jsonrpc":"2.0","method":"driverState","params":{"state":"piece 4"}}"#,
        r#"{"jsonrpc":"2.0","method":"other"}"#,
    ] {
        s.remote.send(line).await;
    }
    until_reported(&s.progress, |p| {
        p.driver_state.is_some() && p.log_tail.len() == 2
    })
    .await;
    let hash = "a".repeat(64);
    let actions = r#"[{"name":"Play","executable":"game.exe"}]"#;
    s.remote
        .send(&format!(
            r#"{{"jsonrpc":"2.0","id":1,"result":{{"expectedTreeHash":"tree:blake3:{hash}","content":{{"actions":{actions}}}}}}}"#
        ))
        .await;
    assert_eq!(s.remote.read().await, None, "stdin closes after the result");
    s.remote.exit.send_replace(true);

    let delivery = outcome(s.task).await.unwrap();
    assert_eq!(delivery.content.actions[0].executable, "game.exe");
    assert_eq!(delivery.expected_tree_hash.unwrap().hex(), hash);
    let progress = s.progress.snapshot();
    assert_eq!(progress.bytes_done, 5);
    assert_eq!(progress.bytes_total, Some(10));
    assert_eq!(progress.bytes_per_second, Some(2.5));
    assert_eq!(progress.driver_state.as_deref(), Some("piece 4"));
    assert!(progress.log_tail.contains(&"halfway".to_owned()));
    assert!(
        progress
            .log_tail
            .contains(&"[stderr] warming up".to_owned())
    );
    assert!(s.remote.killed.load(Ordering::SeqCst));
}

#[tokio::test]
async fn a_sidecar_that_stays_after_its_result_is_killed() {
    let mut s = start(LONG, SHORT).await;
    s.remote.send(RESULT).await;
    outcome(s.task).await.unwrap();
    assert!(s.remote.was_killed());
}

#[tokio::test]
async fn a_second_response_breaks_the_protocol() {
    let mut s = start(LONG, LONG).await;
    s.remote.send(&format!("{RESULT}\n{RESULT}")).await;
    fails(s.task, "sidecar.protocol", false).await;
    assert!(s.remote.killed.load(Ordering::SeqCst));
}

#[tokio::test]
async fn an_error_response_is_the_providers_error() {
    let mut s = start(LONG, SHORT).await;
    s.remote
        .send(r#"{"jsonrpc":"2.0","id":1,"error":{"code":1,"message":"no","data":{"code":"depot.denied","retryable":true,"action":"Sign in."}}}"#)
        .await;
    let error = fails(s.task, "depot.denied", true).await;
    assert_eq!(error.action.as_deref(), Some("Sign in."));
}

#[tokio::test]
async fn cancel_is_sent_once_and_the_answer_honoured() {
    let mut s = start(LONG, LONG).await;
    s.cancel.send_replace(true);
    assert_eq!(s.remote.read().await.unwrap()["method"], "cancel");
    s.remote.send(RESULT).await;
    assert_eq!(s.remote.read().await, None, "nothing follows the cancel");
    s.remote.exit.send_replace(true);
    outcome(s.task).await.unwrap();
}

#[tokio::test]
async fn an_ignored_cancel_ends_in_a_kill() {
    let s = start(LONG, SHORT).await;
    s.cancel.send_replace(true);
    fails(s.task, "sidecar.cancelled", true).await;
    assert!(s.remote.killed.load(Ordering::SeqCst));
}

#[tokio::test]
async fn a_silent_sidecar_times_out() {
    let s = start(SHORT, LONG).await;
    fails(s.task, "sidecar.timeout", true).await;
    assert!(s.remote.was_killed());
}

#[tokio::test]
async fn a_line_that_is_not_json_breaks_the_protocol() {
    let mut s = start(LONG, LONG).await;
    s.remote.send("Downloading...").await;
    fails(s.task, "sidecar.protocol", false).await;
    assert!(s.remote.killed.load(Ordering::SeqCst));
}

#[tokio::test]
async fn an_oversize_line_breaks_the_protocol() {
    let mut s = start(LONG, LONG).await;
    let line = vec![b'x'; MAX_STDOUT_LINE + 2];
    // The host stops reading partway, so the write may fail.
    let _ = s.remote.stdout.write_all(&line).await;
    fails(s.task, "sidecar.protocol", false).await;
}

#[tokio::test]
async fn an_exit_without_a_response_is_reported() {
    let s = start(LONG, LONG).await;
    s.remote.exit.send_replace(true);
    let error = fails(s.task, "sidecar.exited", true).await;
    assert!(error.message.contains("exit"), "{}", error.message);
}

#[tokio::test]
async fn closed_output_without_an_exit_is_reported() {
    let s = start(LONG, LONG).await;
    drop(s.remote.stdout);
    fails(s.task, "sidecar.exited", true).await;
}

#[tokio::test]
async fn a_response_written_just_before_the_exit_is_read() {
    let mut s = start(LONG, LONG).await;
    s.remote.send(RESULT).await;
    s.remote.exit.send_replace(true);
    outcome(s.task).await.unwrap();
}

#[tokio::test]
async fn dropping_the_session_drops_the_process() {
    let s = start(LONG, LONG).await;
    assert!(!s.remote.dropped.load(Ordering::SeqCst));
    s.task.abort();
    assert!(s.task.await.unwrap_err().is_cancelled());
    assert!(s.remote.dropped.load(Ordering::SeqCst));
}
