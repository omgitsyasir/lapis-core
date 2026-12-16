use serde_json::json;
use tokio::time::advance;

use super::*;
use crate::process::SidecarProcess;
use crate::test_support::{Remote, fake_sidecar};

const LIMIT: Duration = Duration::from_secs(60);

struct Bed {
    channel: DaemonChannel,
    remote: Remote,
    notes: mpsc::Receiver<Notification>,
}

fn bed() -> Bed {
    let (mut process, remote) = fake_sidecar();
    let pipes = process.take_pipes().unwrap();
    let (channel, notes, _) = DaemonChannel::start(pipes, Arc::new(|_| {}));
    Bed {
        channel,
        remote,
        notes,
    }
}

fn call(
    channel: &DaemonChannel,
    method: &'static str,
) -> tokio::task::JoinHandle<Result<Value, CallError>> {
    let channel = channel.clone();
    tokio::spawn(async move { channel.call(method, json!({"m": method}), LIMIT).await })
}

fn result(id: u64, value: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "result": value}).to_string()
}

#[tokio::test(start_paused = true)]
async fn eight_calls_are_in_flight_and_the_ninth_waits() {
    let mut bed = bed();
    let methods = ["m1", "m2", "m3", "m4", "m5", "m6", "m7", "m8", "m9"];
    let calls: Vec<_> = methods.iter().map(|m| call(&bed.channel, m)).collect();

    for expected in 1..=8 {
        let request = bed.remote.read().await.unwrap();
        assert_eq!(request["id"], expected);
    }
    assert!(
        timeout(Duration::from_secs(5), bed.remote.read())
            .await
            .is_err()
    );

    bed.remote.send(&result(3, json!("three"))).await;
    let ninth = bed.remote.read().await.unwrap();
    assert_eq!(
        (ninth["id"].as_u64(), ninth["method"].as_str()),
        (Some(9), Some("m9"))
    );
    for id in [1, 2, 4, 5, 6, 7, 8, 9] {
        bed.remote.send(&result(id, json!(id))).await;
    }
    for (index, handle) in calls.into_iter().enumerate() {
        let expected = if index == 2 {
            json!("three")
        } else {
            json!(index + 1)
        };
        assert_eq!(handle.await.unwrap(), Ok(expected));
    }
}

#[tokio::test(start_paused = true)]
async fn responses_in_any_order_are_matched_by_id() {
    let mut bed = bed();
    let first = call(&bed.channel, "a");
    let second = call(&bed.channel, "b");
    let third = call(&bed.channel, "c");
    for _ in 0..3 {
        bed.remote.read().await.unwrap();
    }

    bed.remote.send(&result(3, json!("c"))).await;
    bed.remote.send(&result(1, json!("a"))).await;
    bed.remote.send(&result(2, json!("b"))).await;

    assert_eq!(first.await.unwrap(), Ok(json!("a")));
    assert_eq!(second.await.unwrap(), Ok(json!("b")));
    assert_eq!(third.await.unwrap(), Ok(json!("c")));
}

#[tokio::test(start_paused = true)]
async fn a_timeout_sends_cancel_and_a_late_answer_is_ignored() {
    let mut bed = bed();
    let channel = bed.channel.clone();
    let slow = tokio::spawn(async move {
        channel
            .call("slow", json!({}), Duration::from_secs(5))
            .await
    });
    assert_eq!(bed.remote.read().await.unwrap()["id"], 1);

    advance(Duration::from_secs(6)).await;

    assert_eq!(slow.await.unwrap(), Err(CallError::Timeout));
    let cancel = bed.remote.read().await.unwrap();
    assert_eq!(
        cancel,
        json!({"jsonrpc": "2.0", "method": "$/cancel", "params": {"id": 1}})
    );
    bed.remote.send(&result(1, json!("late"))).await;
    let next = call(&bed.channel, "next");
    assert_eq!(bed.remote.read().await.unwrap()["id"], 2);
    bed.remote.send(&result(2, json!("ok"))).await;
    assert_eq!(next.await.unwrap(), Ok(json!("ok")));
    assert!(bed.channel.shared.end.borrow().is_none());
}

#[tokio::test(start_paused = true)]
async fn dropping_a_call_cancels_it() {
    let mut bed = bed();
    let handle = call(&bed.channel, "gone");
    assert_eq!(bed.remote.read().await.unwrap()["id"], 1);

    handle.abort();

    let cancel = bed.remote.read().await.unwrap();
    assert_eq!(cancel["method"], "$/cancel");
    assert_eq!(cancel["params"]["id"], 1);
}

#[tokio::test(start_paused = true)]
async fn a_response_to_an_unissued_id_breaks_the_channel() {
    let mut bed = bed();
    let pending = call(&bed.channel, "a");
    bed.remote.read().await.unwrap();

    bed.remote.send(&result(99, json!(1))).await;

    assert!(matches!(
        bed.channel.ended().await,
        ChannelEnd::ProtocolBroken(_)
    ));
    assert_eq!(pending.await.unwrap(), Err(CallError::NotRunning));
    let after = bed.channel.call("b", json!({}), LIMIT).await;
    assert_eq!(after, Err(CallError::NotRunning));
}

#[tokio::test(start_paused = true)]
async fn a_line_that_is_not_json_breaks_the_channel() {
    let mut bed = bed();
    bed.remote.send("hello there").await;
    assert!(matches!(
        bed.channel.ended().await,
        ChannelEnd::ProtocolBroken(_)
    ));
}

#[tokio::test(start_paused = true)]
async fn a_line_over_8_mib_breaks_the_channel() {
    let mut bed = bed();
    let long = "a".repeat(8 * 1024 * 1024 + 1);
    bed.remote.send(&long).await;
    let ended = bed.channel.ended().await;
    assert_eq!(
        ended,
        ChannelEnd::ProtocolBroken("a line is over 8 MiB".into())
    );
}

#[tokio::test(start_paused = true)]
async fn a_request_from_the_sidecar_is_answered_not_found_and_calls_go_on() {
    let mut bed = bed();
    bed.remote
        .send(r#"{"jsonrpc":"2.0","id":"x1","method":"x.ask","params":{}}"#)
        .await;

    let answer = bed.remote.read().await.unwrap();
    assert_eq!(
        answer,
        json!({"jsonrpc": "2.0", "id": "x1", "error": {"code": -32601, "message": "method not found"}})
    );
    let after = call(&bed.channel, "status");
    assert_eq!(bed.remote.read().await.unwrap()["id"], 1);
    bed.remote.send(&result(1, json!({"state": "ok"}))).await;
    assert_eq!(after.await.unwrap(), Ok(json!({"state": "ok"})));
    assert!(bed.channel.shared.end.borrow().is_none());
}

#[tokio::test(start_paused = true)]
async fn notifications_are_forwarded_in_order_and_progress_goes_to_its_call() {
    let mut bed = bed();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let progress: ProgressFn =
        Arc::new(move |p| sink.lock().unwrap().push((p.bytes_done, p.bytes_total)));
    let channel = bed.channel.clone();
    let upload = tokio::spawn(async move {
        channel
            .call_with_progress("putBlob", json!({}), LIMIT, Some(progress))
            .await
    });
    assert_eq!(bed.remote.read().await.unwrap()["id"], 1);

    bed.remote
        .send(r#"{"jsonrpc":"2.0","method":"remoteChanged","params":{"remoteId":"r"}}"#)
        .await;
    bed.remote.send(r#"{"jsonrpc":"2.0","method":"progress","params":{"requestId":1,"bytesDone":5,"bytesTotal":9}}"#).await;
    bed.remote
        .send(r#"{"jsonrpc":"2.0","method":"progress","params":{"requestId":77,"bytesDone":1}}"#)
        .await;
    bed.remote
        .send(r#"{"jsonrpc":"2.0","method":"log","params":{"line":"x"}}"#)
        .await;
    bed.remote.send(&result(1, json!({}))).await;

    upload.await.unwrap().unwrap();
    assert_eq!(*seen.lock().unwrap(), [(5, Some(9))]);
    let methods = [
        bed.notes.recv().await.unwrap().0,
        bed.notes.recv().await.unwrap().0,
        bed.notes.recv().await.unwrap().0,
    ];
    assert_eq!(methods, ["remoteChanged", "progress", "log"]);
}

#[tokio::test(start_paused = true)]
async fn errors_are_failures_and_method_not_found_is_unsupported() {
    let mut bed = bed();
    let failing = call(&bed.channel, "configure");
    let missing = call(&bed.channel, "test");
    bed.remote.read().await.unwrap();
    bed.remote.read().await.unwrap();

    bed.remote
        .send(r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"no","data":{"code":"remote.invalid-config","paths":["/a"]}}}"#)
        .await;
    bed.remote
        .send(r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32601,"message":"nope"}}"#)
        .await;

    let Err(CallError::Failed(failure)) = failing.await.unwrap() else {
        panic!()
    };
    assert_eq!(failure.code, "remote.invalid-config");
    assert_eq!(failure.paths(), ["/a"]);
    assert_eq!(missing.await.unwrap(), Err(CallError::Unsupported));
}

#[tokio::test(start_paused = true)]
async fn stdout_closing_fails_pending_and_later_calls() {
    let mut bed = bed();
    let pending = call(&bed.channel, "a");
    bed.remote.read().await.unwrap();

    drop(bed.remote.stdout);

    assert_eq!(bed.channel.ended().await, ChannelEnd::Closed);
    assert_eq!(pending.await.unwrap(), Err(CallError::NotRunning));
    assert_eq!(
        bed.channel.call("b", json!({}), LIMIT).await,
        Err(CallError::NotRunning)
    );
}

#[tokio::test(start_paused = true)]
async fn shutdown_and_notifications_are_written_without_ids() {
    let mut bed = bed();
    bed.channel
        .notify("hostParamsChanged", &json!({"hostParams": {"k": 1}}));
    bed.channel.send_shutdown();

    let first = bed.remote.read().await.unwrap();
    assert_eq!(
        first,
        json!({"jsonrpc": "2.0", "method": "hostParamsChanged", "params": {"hostParams": {"k": 1}}})
    );
    let second = bed.remote.read().await.unwrap();
    assert_eq!(second, json!({"jsonrpc": "2.0", "method": "shutdown"}));
}
