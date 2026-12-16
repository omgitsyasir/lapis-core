//! The queue of one service: the rate, coalescing, the cap and `eventsDropped`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;
use uuid::Uuid;

use super::*;

type Sent = Arc<Mutex<Vec<(Instant, Value)>>>;

fn note(kind: &'static str, game: u128, n: u64) -> Note {
    Note {
        kind,
        game_id: Some(Uuid::from_u128(game)),
        params: json!({"type": kind, "n": n}),
    }
}

/// An outbox that records what it sends and when, and the record.
fn recording() -> (Arc<Outbox>, Sent) {
    let sent = Sent::default();
    let sink = Arc::clone(&sent);
    let outbox = Outbox::new(move |params| {
        sink.lock().unwrap().push((Instant::now(), params.clone()));
    });
    (outbox, sent)
}

fn kinds(sent: &Sent) -> Vec<String> {
    let all = sent.lock().unwrap();
    all.iter()
        .map(|(_, p)| p["type"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn no_more_than_twenty_are_sent_in_any_second_and_none_is_lost_or_reordered() {
    let (outbox, sent) = recording();
    for n in 0..45 {
        outbox.push(note("gameChanged", n.into(), n));
    }
    spawn(Arc::clone(&outbox));
    tokio::time::sleep(Duration::from_secs(5)).await;

    let all = sent.lock().unwrap();
    let order: Vec<u64> = all.iter().map(|(_, p)| p["n"].as_u64().unwrap()).collect();
    assert_eq!(order, (0..45).collect::<Vec<_>>());
    for window in all.windows(21) {
        let span = window[20].0 - window[0].0;
        assert!(span >= Duration::from_secs(1), "21 sends within {span:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_latest_presence_stats_and_pids_replace_the_queued_ones_in_place() {
    let (outbox, sent) = recording();
    outbox.push(note("runStarted", 1, 0));
    for n in 0..30 {
        outbox.push(note("richPresence", 1, n));
        outbox.push(note("statsUpdated", 1, n));
        outbox.push(note("runPidsChanged", 1, n));
    }
    outbox.push(note("richPresence", 2, 7));
    for n in 0..3 {
        outbox.push(note("gameChanged", 1, n));
    }
    // One of each kind for game 1, one for game 2 and the three that are never merged.
    assert_eq!(outbox.len(), 1 + 3 + 1 + 3);
    spawn(Arc::clone(&outbox));
    tokio::time::sleep(Duration::from_secs(2)).await;

    let all = sent.lock().unwrap();
    assert_eq!(all[0].1["type"], "runStarted");
    let latest = |kind: &str| {
        all.iter()
            .filter(|(_, p)| p["type"] == kind)
            .map(|(_, p)| p["n"].as_u64().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(latest("richPresence"), [29, 7]);
    assert_eq!(latest("statsUpdated"), [29]);
    assert_eq!(latest("runPidsChanged"), [29]);
    assert_eq!(latest("gameChanged"), [0, 1, 2]);
}

#[tokio::test(start_paused = true)]
async fn run_started_and_run_ended_are_never_merged_or_dropped_past_the_cap() {
    let (outbox, _) = recording();
    for n in 0..CAP as u64 {
        outbox.push(note("gameChanged", n.into(), n));
    }
    assert_eq!(outbox.len(), CAP);
    assert_eq!(
        outbox.push(note("gameChanged", 9, 9)),
        Pushed::Dropped { report: true }
    );
    // Reported once a second, not for each.
    assert_eq!(
        outbox.push(note("richPresence", 9, 9)),
        Pushed::Dropped { report: false }
    );
    for n in 0..25u64 {
        let game = (5000 + n).into();
        assert_eq!(outbox.push(note("runStarted", game, n)), Pushed::Queued);
        assert_eq!(outbox.push(note("runEnded", game, n)), Pushed::Queued);
    }
    assert_eq!(outbox.len(), CAP + 50);

    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(
        outbox.push(note("gameChanged", 9, 9)),
        Pushed::Dropped { report: true }
    );
}

#[tokio::test(start_paused = true)]
async fn the_service_is_told_how_many_were_dropped_before_any_newer_event() {
    let (outbox, sent) = recording();
    for n in 0..CAP as u64 {
        outbox.push(note("gameChanged", n.into(), n));
    }
    for n in 0..5 {
        outbox.push(note("achievementUnlocked", 3, n));
    }
    spawn(Arc::clone(&outbox));
    // Room again after the first send; what comes now is newer than the drops.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(outbox.push(note("runEnded", 8, 0)), Pushed::Queued);
    tokio::time::sleep(Duration::from_secs(60)).await;

    let all = sent.lock().unwrap();
    assert_eq!(all.len(), CAP + 2);
    let (notice, newer) = (&all[CAP].1, &all[CAP + 1].1);
    assert_eq!(notice, &json!({"type": "eventsDropped", "count": 5}));
    assert_eq!(newer["type"], "runEnded");
    let dropped = all
        .iter()
        .filter(|(_, p)| p["type"] == "achievementUnlocked");
    assert_eq!(dropped.count(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_service_that_caught_up_hears_of_the_drops_without_another_event() {
    let (outbox, sent) = recording();
    for n in 0..CAP as u64 {
        outbox.push(note("gameChanged", n.into(), n));
    }
    outbox.push(note("gameChanged", 1, 1));
    spawn(Arc::clone(&outbox));
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(kinds(&sent).last().unwrap(), "eventsDropped");
    assert_eq!(outbox.len(), 0);
}

#[tokio::test(start_paused = true)]
async fn closing_forgets_what_is_queued_and_ends_the_drain() {
    let (outbox, sent) = recording();
    for n in 0..30 {
        outbox.push(note("gameChanged", n.into(), n));
    }
    spawn(Arc::clone(&outbox));
    tokio::task::yield_now().await;
    outbox.close();
    assert_eq!(outbox.push(note("runStarted", 1, 0)), Pushed::Queued);
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(sent.lock().unwrap().len() <= 20);
    assert_eq!(outbox.len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_flush_sends_what_the_rate_allows_at_once_and_the_drain_the_rest_later() {
    let (outbox, sent) = recording();
    for n in 0..25 {
        outbox.push(note("gameChanged", n.into(), n));
    }
    outbox.flush();
    assert_eq!(sent.lock().unwrap().len(), MAX_PER_SECOND);
    spawn(Arc::clone(&outbox));
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(sent.lock().unwrap().len(), 25);
}
