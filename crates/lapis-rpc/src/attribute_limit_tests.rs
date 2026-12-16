//! `setRunAttribute` is limited to 10 a second per connection on top of the run's own
//! allowance. Paused time, moved only by `advance`; no timers are pending while a test waits
//! for the server, so the clock never moves by itself.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::time::advance;

use crate::hub::MAX_PER_TOKEN;
use crate::limit::BURST;
use crate::test_support::{Client, request, server};

fn set(id: u64) -> String {
    request(
        id,
        "setRunAttribute",
        json!({"key": "private", "value": "true"}),
    )
}

fn flush(id: u64) -> String {
    request(id, "saveFlush", json!({"platform": "quiet"}))
}

fn limited(answer: &Value) -> bool {
    answer["error"]["data"]["code"] == "ipc.rateLimited"
}

fn passed(answer: &Value) -> bool {
    answer["result"].is_object()
}

/// All the lines in one write, then one answer for each, read without a timer.
async fn burst(client: &mut Client, lines: Vec<String>) -> Vec<Value> {
    let all: String = lines.iter().map(|line| format!("{line}\n")).collect();
    client.writer.write_all(all.as_bytes()).await.unwrap();
    let mut answers = Vec::new();
    for _ in &lines {
        let mut line = String::new();
        client.reader.read_line(&mut line).await.unwrap();
        answers.push(serde_json::from_str(&line).unwrap());
    }
    answers
}

fn sets(ids: std::ops::Range<u64>) -> Vec<String> {
    ids.map(set).collect()
}

#[tokio::test]
async fn the_eleventh_set_run_attribute_in_a_burst_is_rate_limited_and_the_rest_is_not() {
    let (server, _handler, endpoint) = server().await;
    let mut first = Client::hello(&endpoint, 1).await;
    let mut second = Client::hello(&endpoint, 1).await;
    tokio::time::pause();

    let answers = burst(&mut first, sets(1..12)).await;
    assert!(answers[..10].iter().all(passed), "{answers:?}");
    assert!(limited(&answers[10]), "{:?}", answers[10]);

    // Other methods on the limited connection still pass.
    let other = burst(&mut first, vec![flush(20)]).await;
    assert!(passed(&other[0]), "{other:?}");

    // A second connection of the same run has its own 10.
    let answers = burst(&mut second, sets(30..40)).await;
    assert!(answers.iter().all(passed), "{answers:?}");
    let answers = burst(&mut second, sets(40..41)).await;
    assert!(limited(&answers[0]), "{answers:?}");

    // After a second the first connection may make 10 more.
    advance(Duration::from_secs(1)).await;
    let answers = burst(&mut first, sets(50..60)).await;
    assert!(answers.iter().all(passed), "{answers:?}");
    server.shutdown().await;
}

#[tokio::test]
async fn an_empty_run_allowance_limits_set_run_attribute_whatever_the_connection_has_left() {
    let (server, _handler, endpoint) = server().await;
    let mut busy = Client::hello(&endpoint, 1).await;
    let mut fresh = Client::hello(&endpoint, 1).await;
    tokio::time::pause();

    let spent = (0..u64::from(BURST)).map(flush).collect();
    let answers = burst(&mut busy, spent).await;
    assert!(answers.iter().all(passed), "{}", answers.len());

    // The connection's own 10 are untouched, but the run has nothing left.
    let answers = burst(&mut fresh, sets(1..2)).await;
    assert!(limited(&answers[0]), "{answers:?}");
    let answers = burst(&mut fresh, vec![flush(2)]).await;
    assert!(limited(&answers[0]), "{answers:?}");

    // The run earns 20 a second, and the refused set cost the connection nothing.
    advance(Duration::from_secs(1)).await;
    let answers = burst(&mut fresh, sets(3..13)).await;
    assert!(answers.iter().all(passed), "{answers:?}");
    server.shutdown().await;
}

#[tokio::test]
async fn the_attribute_allowance_is_per_connection_not_per_run() {
    let (server, _handler, endpoint) = server().await;
    let mut clients = Vec::new();
    for _ in 0..MAX_PER_TOKEN {
        clients.push(Client::hello(&endpoint, 1).await);
    }
    tokio::time::pause();
    for client in &mut clients {
        let answers = burst(client, sets(1..11)).await;
        assert!(answers.iter().all(passed), "{answers:?}");
    }
    server.shutdown().await;
}

#[tokio::test]
async fn a_run_over_answer_to_set_run_attribute_closes_the_connection_like_any_other() {
    let (server, _handler, endpoint) = server().await;
    let mut client = Client::hello(&endpoint, 1).await;

    let answer = client
        .ask(&request(1, "setRunAttribute", json!({"key": "over"})))
        .await;
    assert_eq!(answer["error"]["data"]["code"], "ipc.runOver", "{answer}");
    assert_eq!(client.rest().await, b"");
    server.shutdown().await;
}

#[tokio::test]
async fn a_refusal_without_paths_leaves_data_paths_out() {
    let (server, _handler, endpoint) = server().await;
    let mut client = Client::hello(&endpoint, 1).await;

    let plain = client
        .ask(&request(1, "setRunAttribute", json!({"key": "refuse"})))
        .await;
    assert_eq!(
        plain["error"]["data"],
        json!({"code": "test.refused"}),
        "{plain}"
    );
    server.shutdown().await;
}
