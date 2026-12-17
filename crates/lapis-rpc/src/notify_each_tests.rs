//! `IpcServer::notify_each`: every connection that has said hello, as the caller decides.

use crate::Notification;
use crate::test_support::{Client, server, token};

#[tokio::test]
async fn notify_each_reaches_every_run_as_the_caller_decides() {
    let (server, _, endpoint) = server().await;
    let mut one = Client::hello(&endpoint, 1).await;
    let mut two = Client::hello(&endpoint, 2).await;
    // Connected, but it has said no hello: it is not asked about.
    let mut silent = Client::connect(&endpoint).await;

    let mut asked = Vec::new();
    server.notify_each(|connection| {
        asked.push((connection.token.clone(), connection.id));
        Some(match connection.token == &token(1) {
            true => Notification::Suspended,
            false => Notification::Resumed,
        })
    });
    assert_eq!(asked.len(), 2);
    assert_ne!(asked[0].1, asked[1].1);
    assert_eq!(one.receive().await.unwrap()["method"], "suspended");
    assert_eq!(two.receive().await.unwrap()["method"], "resumed");

    server.notify_each(|_| None);
    server.shutdown().await;
    assert!(one.rest().await.is_empty());
    assert!(silent.rest().await.is_empty());
}
