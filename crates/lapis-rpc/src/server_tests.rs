use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::time::timeout;

use crate::frame::MAX_LINE;
use crate::hub::{MAX_CONNECTIONS, MAX_PER_TOKEN, MAX_UNPROVEN};
use crate::limit::BURST;
use crate::test_support::{Client, PATIENCE, game, name, request, server, server_named, token};
use crate::types::{AchievementDetails, AchievementUnlockedNotice};
use crate::{ClientMessage, Notification, bind};

fn flush(id: u64, platform: &str) -> String {
    request(id, "saveFlush", json!({"platform": platform}))
}

#[tokio::test]
async fn each_request_gets_one_answer_and_a_notification_none() {
    let (server, handler, endpoint) = server().await;
    let mut client = Client::hello(&endpoint, 1).await;

    client
        .send(r#"{"jsonrpc":"2.0","method":"saveFlush","params":{"platform":"quiet"}}"#)
        .await;
    client.send(r#"{"jsonrpc":"2.0","method":"nothing"}"#).await;
    let answer = client.ask(&flush(5, "steam")).await;
    assert_eq!(answer, json!({"jsonrpc": "2.0", "id": 5, "result": {}}));
    assert_eq!(handler.seen.lock().unwrap().len(), 2);
    assert!(
        handler
            .seen
            .lock()
            .unwrap()
            .iter()
            .all(|(g, _)| *g == game(1))
    );

    for (line, code) in [
        ("{".to_owned(), -32700),
        ("[]".to_owned(), -32600),
        (Client::hello_line(1), -32600),
        (request(6, "nothing", json!({})), -32601),
        (flush(7, "no good"), -32602),
    ] {
        assert_eq!(client.ask(&line).await["error"]["code"], code, "{line}");
    }
    let refused = client.ask(&flush(8, "refuse")).await;
    assert_eq!(refused["error"]["code"], -32000);
    assert_eq!(refused["error"]["data"]["code"], "test.refused");
    assert_eq!(refused["error"]["message"], "test.refused");

    server.shutdown().await;
    assert!(client.rest().await.is_empty());
}

#[tokio::test]
async fn a_connection_that_proves_nothing_is_closed_without_a_word() {
    let (server, handler, endpoint) = server().await;
    let long = "x".repeat(MAX_LINE + 1);
    let wrong = request(1, "hello", json!({"token": "nobody"}));
    let none = request(1, "hello", json!({}));
    for first in [wrong, none, flush(1, "steam"), "garbage".to_owned(), long] {
        let mut client = Client::connect(&endpoint).await;
        client.try_send(first.as_bytes()).await;
        assert_eq!(client.rest().await, b"", "{first:.40}");
    }

    let mut silent = Client::connect(&endpoint).await;
    let started = Instant::now();
    assert_eq!(silent.rest().await, b"");
    assert!(started.elapsed() >= Duration::from_secs(4));

    assert!(handler.seen.lock().unwrap().is_empty());
    server.shutdown().await;
}

#[tokio::test]
async fn connections_are_limited() {
    let (server, _, endpoint) = server().await;

    let mut unproven = Vec::new();
    for _ in 0..MAX_UNPROVEN {
        unproven.push(Client::connect(&endpoint).await);
    }
    let mut one_more = Client::connect(&endpoint).await;
    let started = Instant::now();
    assert_eq!(one_more.rest().await, b"");
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "only by the deadline"
    );
    // Those that leave make room.
    drop(unproven);
    tokio::time::sleep(Duration::from_millis(200)).await;

    let mut proven = Vec::new();
    for n in 0..u32::try_from(MAX_CONNECTIONS / MAX_PER_TOKEN).unwrap() {
        for _ in 0..MAX_PER_TOKEN {
            proven.push(Client::hello(&endpoint, n).await);
        }
        if n == 0 {
            let mut fifth = Client::connect(&endpoint).await;
            let answer = fifth.ask(&Client::hello_line(0)).await;
            assert_eq!(answer["error"]["data"]["code"], "ipc.tooManyConnections");
            assert!(fifth.rest().await.is_empty());
        }
    }
    let mut too_many = Client::connect(&endpoint).await;
    assert_eq!(too_many.rest().await, b"");
    server.shutdown().await;
}

#[tokio::test]
async fn requests_are_rate_limited_per_run_and_reconnecting_buys_none() {
    let (server, handler, endpoint) = server().await;
    let mut client = Client::hello(&endpoint, 1).await;
    let (mut done, mut limited) = (0, 0);
    for id in 0..u64::from(BURST) * 2 {
        let answer = client.ask(&flush(id, "steam")).await;
        match answer["error"]["data"]["code"].as_str() {
            Some("ipc.rateLimited") => limited += 1,
            _ => done += 1,
        }
    }
    assert!(
        done >= BURST && limited > 0,
        "{done} done, {limited} limited"
    );
    let before = handler.seen.lock().unwrap().len();

    let mut again = Client::hello(&endpoint, 1).await;
    for id in 0..20 {
        again.send(&flush(id, "steam")).await;
    }
    let mut refused = 0;
    for _ in 0..20 {
        let answer = again.receive().await.unwrap();
        refused += u32::from(answer["error"].is_object());
    }
    assert!(refused > 0);
    assert!(handler.seen.lock().unwrap().len() < before + 20);

    // Another run has its own allowance.
    let mut other = Client::hello(&endpoint, 2).await;
    assert_eq!(other.ask(&flush(1, "steam")).await["result"], json!({}));
    server.shutdown().await;
}

#[tokio::test]
async fn an_over_long_line_closes_only_its_connection() {
    let (server, _, endpoint) = server().await;
    let mut first = Client::hello(&endpoint, 1).await;
    let mut second = Client::hello(&endpoint, 2).await;

    first.try_send(&vec![b'a'; MAX_LINE + 1]).await;

    assert!(first.rest().await.is_empty());
    assert!(second.ask(&flush(1, "steam")).await["result"].is_object());
    server.shutdown().await;
}

#[tokio::test]
async fn a_run_that_is_over_is_told_and_cut_off() {
    let (server, _, endpoint) = server().await;
    let mut client = Client::hello(&endpoint, 1).await;
    let answer = client.ask(&flush(1, "over")).await;
    assert_eq!(answer["error"]["data"]["code"], "ipc.runOver");
    assert!(client.rest().await.is_empty());
    server.shutdown().await;
}

#[tokio::test]
async fn notifications_reach_their_run_until_it_is_dropped() {
    let (server, _, endpoint) = server().await;
    let mut one = Client::hello(&endpoint, 1).await;
    let mut two = Client::hello(&endpoint, 2).await;

    server.notify(&token(1), &Notification::Suspended);
    let unlocked = Notification::AchievementUnlocked(AchievementUnlockedNotice {
        api_name: "A".into(),
        unlocked_at: "2026-01-01T00:00:00Z".into(),
        details: Default::default(),
    });
    server.notify(&token(2), &unlocked);
    let told = one.receive().await.unwrap();
    assert_eq!(told["method"], "suspended");
    assert_eq!(told.get("id"), None);
    assert_eq!(two.receive().await.unwrap()["params"]["apiName"], "A");

    // Its own token, and another game's: nothing happens.
    server.retain(game(1), Some(&token(1)));
    server.retain(game(3), None);
    server.notify(&token(1), &Notification::Resumed);
    assert_eq!(one.receive().await.unwrap()["method"], "resumed");

    server.retain(game(1), Some(&token(9)));
    assert!(one.rest().await.is_empty());
    assert!(two.ask(&flush(1, "steam")).await["result"].is_object());
    server.shutdown().await;
}

#[tokio::test]
async fn what_was_queued_before_a_run_is_dropped_still_arrives() {
    let (server, _, endpoint) = server().await;
    let mut one = Client::hello(&endpoint, 1).await;

    // Queued and dropped at once: the connection must write the line before it closes.
    for _ in 0..20 {
        server.notify(&token(1), &Notification::Resumed);
    }
    server.retain(game(1), Some(&token(9)));
    let rest = one.rest().await;
    let lines = String::from_utf8(rest).unwrap();
    assert_eq!(lines.lines().count(), 20, "{lines}");
    assert!(lines.lines().all(|l| l.contains("resumed")));
    server.shutdown().await;
}

#[tokio::test]
async fn a_client_that_never_reads_holds_nothing_up() {
    let name = name();
    let (server, _, endpoint) = server_named(&name).await;
    let mut deaf = Client::hello(&endpoint, 1).await;
    // Answers pile up unread as well.
    for id in 0..50 {
        deaf.send(&flush(id, "steam")).await;
    }
    let big = Notification::AchievementUnlocked(AchievementUnlockedNotice {
        api_name: "a".repeat(4096),
        unlocked_at: String::new(),
        details: Default::default(),
    });
    let started = Instant::now();
    for _ in 0..5000 {
        server.notify(&token(1), &big);
    }
    assert!(started.elapsed() < PATIENCE);

    timeout(PATIENCE, server.shutdown()).await.unwrap();
    // With the old client still open.
    bind(&name).await.unwrap();
    let received = deaf.rest().await;
    let lines = received.split(|&b| b == b'\n');
    assert!(lines.filter(|l| !l.is_empty()).count() < 5000);
}

#[tokio::test]
async fn dropping_the_server_ends_its_connections() {
    let (server, handler, endpoint) = server().await;
    let mut client = Client::hello(&endpoint, 1).await;
    let answer = client.ask(&flush(1, "steam")).await;
    assert_eq!(answer["id"], Value::from(1));
    assert!(matches!(
        handler.seen.lock().unwrap().first(),
        Some((_, ClientMessage::SaveFlush(_)))
    ));

    drop(server);
    assert!(client.rest().await.is_empty());
}

#[test]
fn an_unlock_carries_only_what_is_known_about_it() {
    let line = |details| {
        let told = Notification::AchievementUnlocked(AchievementUnlockedNotice {
            api_name: "A".into(),
            unlocked_at: "2026-01-01T00:00:00Z".into(),
            details,
        });
        String::from_utf8(crate::protocol::notification(&told)).unwrap()
    };
    let bare = json!({"jsonrpc": "2.0", "method": "achievementUnlocked",
        "params": {"apiName": "A", "unlockedAt": "2026-01-01T00:00:00Z"}});
    assert_eq!(line(AchievementDetails::default()), bare.to_string());

    let part = line(AchievementDetails {
        name: Some("First".into()),
        rarity: Some("Rare".into()),
        ..Default::default()
    });
    let params = serde_json::from_str::<Value>(&part).unwrap()["params"].clone();
    assert_eq!(params["name"], "First");
    assert_eq!(params["rarity"], "Rare");
    assert_eq!(params.as_object().unwrap().len(), 4, "{part}");
}
