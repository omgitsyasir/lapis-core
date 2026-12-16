//! The catch-up of a service that starts mid-run, the reconcile after missed events, the
//! polling, and what is warned of when a service is started.

use std::collections::BTreeMap;
use std::time::Duration;

use lapis_domain::DiagnosticFilter;
use serde_json::json;
use uuid::Uuid;

use super::reconcile;
use crate::EngineEvent;
use crate::service_feed_events::{FeedRun, now_ms};
use crate::test_feed::{ALL, GAME, SECOND, feed};
use crate::test_remote::{run_for, run_until, settle};
use crate::test_service::Reply;

fn presence(n: u32) -> EngineEvent {
    EngineEvent::RichPresence {
        game_id: GAME,
        platform: "providerA".into(),
        status: None,
        fields: BTreeMap::from([("n".to_owned(), n.to_string())]),
    }
}

#[tokio::test(start_paused = true)]
async fn a_service_started_mid_run_gets_the_run_then_its_latest_presence_right_after_initialize() {
    let f = feed("demand", &["runStarted", "richPresence"], true, |_| {}).await;
    f.launch(GAME).await;
    f.publish(presence(1)).await;
    f.publish(presence(2)).await;
    assert_eq!(f.rig.sidecar.spawned(), 0);

    f.rig.sidecar.reply("ping", Reply::Result(json!({})));
    f.rig.call("ping", json!({})).await.unwrap();
    let methods = f.rig.sidecar.methods();
    assert_eq!(&methods[..4], ["initialize", "event", "event", "ping"]);
    let events = f.events();
    assert_eq!(events[0]["type"], "runStarted");
    assert_eq!(events[0]["runId"], f.run_id(GAME).to_string());
    assert_eq!(events[0]["pids"], json!([std::process::id()]));
    assert_eq!(events[1]["type"], "richPresence");
    assert_eq!(events[1]["fields"], json!({"n": "2"}));

    // A restart is caught up again, with the run's original start.
    f.rig.sidecar.crash();
    assert!(
        run_until(Duration::from_secs(120), || async {
            f.rig.sidecar.spawned() == 2
        })
        .await
    );
    run_for(Duration::from_secs(2)).await;
    let started = f.of("runStarted");
    assert_eq!(started.len(), 2);
    assert_eq!(started[1]["startedAtMs"], started[0]["startedAtMs"]);
    assert_eq!(f.of("richPresence").len(), 2);
}

#[tokio::test(start_paused = true)]
async fn the_catch_up_leaves_out_what_the_service_did_not_list() {
    let f = feed("demand", &["richPresence"], true, |_| {}).await;
    f.launch(GAME).await;
    f.publish(presence(1)).await;
    f.rig.call("ping", json!({})).await.unwrap();
    assert!(f.of("runStarted").is_empty());
    assert_eq!(f.of("richPresence").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_lagged_pump_ends_runs_that_are_over_and_starts_those_it_missed() {
    let f = feed("open", &ALL, true, |_| {}).await;
    f.launch(GAME).await;
    let inner = f.rig.engine.shared();
    // A run the pump never heard end, and one it never heard start.
    let ghost = FeedRun {
        run_id: Uuid::from_u128(9),
        started_at_ms: now_ms() - 95_000,
        pids: vec![1],
        attributes: BTreeMap::new(),
        presence: None,
    };
    inner.services.feed.act(None, |runs| {
        runs.insert(SECOND, ghost);
        runs.remove(&GAME);
        None
    });
    reconcile(&inner).await;
    run_for(Duration::from_secs(1)).await;

    let ended = f.of("runEnded");
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0]["gameId"], SECOND.to_string());
    assert_eq!(ended[0]["runId"], Uuid::from_u128(9).to_string());
    assert!(ended[0]["sessionSeconds"].as_u64().unwrap() >= 95);
    let started = f.of("runStarted");
    assert_eq!(started.len(), 2);
    assert_eq!(started[1]["gameId"], GAME.to_string());
    assert_eq!(started[1]["runId"], f.run_id(GAME).to_string());
    // Told once: a second reconcile finds nothing to say.
    reconcile(&inner).await;
    settle().await;
    assert_eq!(f.events().len(), 3);
}

async fn warnings(events: &[&str], library: bool) -> Vec<String> {
    let f = feed("open", events, library, |_| {}).await;
    settle().await;
    let all = f.rig.engine.diagnostics(DiagnosticFilter::default()).await;
    let all = all.unwrap();
    let warned = all
        .iter()
        .filter(|d| d.code == "extension.serviceEventIgnored");
    warned.map(|d| d.message.clone()).collect()
}

#[tokio::test(start_paused = true)]
async fn only_names_that_are_not_known_and_a_missing_permission_are_warned_of() {
    assert!(
        warnings(&["runStarted", "gameChanged"], true)
            .await
            .is_empty()
    );
    assert!(warnings(&[], false).await.is_empty());

    let unknown = warnings(&["runStarted", "x.other"], true).await;
    assert_eq!(unknown.len(), 1);
    assert!(unknown[0].contains("x.other") && !unknown[0].contains("runStarted"));
    assert!(!unknown[0].contains("library"));

    let missing = warnings(&["runStarted"], false).await;
    assert_eq!(missing.len(), 1);
    assert!(missing[0].contains("`library` permission"), "{missing:?}");
    assert!(!missing[0].contains("does not send"));
}
