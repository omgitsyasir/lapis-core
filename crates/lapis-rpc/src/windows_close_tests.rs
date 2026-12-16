//! A pipe is disconnected when a connection ends, and a disconnect drops what the client has
//! not read yet: the last answer must be flushed to the reader first, within the linger.

use std::time::{Duration, Instant};

use serde_json::json;

use crate::test_support::{Client, request, server};

/// A request that ends the run: answered with `ipc.runOver`, then the connection closes.
fn ends_the_run() -> String {
    request(1, "saveFlush", json!({"platform": "over"}))
}

#[tokio::test]
async fn a_line_written_just_before_the_close_reaches_a_client_that_reads_after_the_close() {
    let (server, _handler, endpoint) = server().await;
    let mut client = Client::hello(&endpoint, 1).await;
    client.send(&ends_the_run()).await;

    // The server has written its answer and is closing; this client has not read a byte.
    tokio::time::sleep(Duration::from_millis(600)).await;

    let answer = client.receive().await.expect("the last answer was lost");
    assert_eq!(answer["error"]["data"]["code"], "ipc.runOver", "{answer}");
    assert_eq!(client.rest().await, b"");
    server.shutdown().await;
}

#[tokio::test]
async fn a_client_that_never_reads_does_not_hold_the_close_beyond_the_linger() {
    let (server, _handler, endpoint) = server().await;
    let mut client = Client::hello(&endpoint, 1).await;
    client.send(&ends_the_run()).await;

    // The 1 s linger is over long before this ends, and the client has read nothing.
    tokio::time::sleep(Duration::from_millis(2500)).await;

    // The pipe is closed by now: reading to the end does not wait for anything.
    let started = Instant::now();
    let _ = client.rest().await;
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );

    // Nothing is left behind, such as a flush still waiting for this client.
    server.shutdown().await;
}
