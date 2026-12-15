use std::time::Instant as Clock;

use serde_json::{Value, json};

use super::*;
use crate::test_ipc::{Client, Rig};
use crate::test_support::until;

fn stats(platform: &str, stats: Value) -> Value {
    json!({"platform": platform, "stats": stats})
}

fn values(event: Option<EngineEvent>) -> Value {
    let Some(EngineEvent::StatsUpdated { stats, .. }) = event else {
        panic!("{event:?}");
    };
    serde_json::to_value(stats).unwrap()
}

#[tokio::test]
async fn stats_are_stored_and_told_at_most_once_a_second() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let mut events = engine.subscribe();
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;

    let first = stats("Steam", json!({"kills": 3, "ratio": 0.5}));
    let answer = client.call("statsUpdated", first).await;
    assert_eq!(answer["result"], json!({}), "{answer}");
    let told = |e: &EngineEvent| matches!(e, EngineEvent::StatsUpdated { .. });
    let event = until(&mut events, told).await.pop();
    let shape = serde_json::to_value(event.as_ref().unwrap()).unwrap();
    assert_eq!(shape["type"], "statsUpdated");
    assert_eq!(shape["platform"], "steam");
    assert_eq!(values(event), json!({"kills": 3, "ratio": 0.5}));

    let started = Clock::now();
    for later in [json!({"kills": 4}), json!({"kills": 5, "deaths": 1})] {
        let answer = client.call("statsUpdated", stats("steam", later)).await;
        assert_eq!(answer["result"], json!({}));
    }
    let merged = until(&mut events, told).await.pop();
    assert!(started.elapsed().as_millis() > 500);
    assert_eq!(values(merged), json!({"kills": 5, "deaths": 1}));

    let held = engine.game_stats(game).await.unwrap();
    let held: Vec<_> = held
        .iter()
        .map(|s| (s.name.as_str(), s.value.to_string()))
        .collect();
    let want = [("deaths", "1"), ("kills", "5"), ("ratio", "0.5")];
    assert_eq!(held, want.map(|(n, v)| (n, v.to_owned())));
    let kills = engine.game_stats(game).await.unwrap().remove(1);
    assert!(kills.value.is_u64());
    assert_eq!(serde_json::to_value(&kills).unwrap()["value"], json!(5));

    let unknown = engine.game_stats(Uuid::new_v4()).await.unwrap_err();
    assert_eq!(unknown.code, "game.notFound");
    rig.exit(70);
    engine.shutdown().await;
}

#[tokio::test]
async fn stats_out_of_bounds_are_invalid_params() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;

    let many: serde_json::Map<String, Value> =
        (0..101).map(|n| (n.to_string(), json!(n))).collect();
    let long = "n".repeat(257);
    for bad in [
        stats("steam", Value::Object(many)),
        stats(
            "steam",
            Value::Object([(long, json!(1))].into_iter().collect()),
        ),
        stats("steam", json!({"": 1})),
        stats("steam", json!({"kills": "3"})),
        stats("steam", json!({"kills": null})),
        stats("no good", json!({"kills": 1})),
        json!({"platform": "steam"}),
    ] {
        let answer = client.call("statsUpdated", bad.clone()).await;
        assert_eq!(answer["error"]["code"], -32602, "{bad}: {answer}");
    }
    let edge: serde_json::Map<String, Value> =
        (0..100).map(|n| (n.to_string(), json!(n))).collect();
    let answer = client
        .call("statsUpdated", stats("steam", Value::Object(edge)))
        .await;
    assert_eq!(answer["result"], json!({}), "{answer}");
    assert!(engine.game_stats(game).await.unwrap().len() <= 100);
    rig.exit(70);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_game_with_too_many_stats_is_refused() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;
    let full: BTreeMap<String, Number> = (0..MAX_STAT_NAMES)
        .map(|n| (n.to_string(), Number::from(1)))
        .collect();
    let now = Utc::now();
    engine
        .inner()
        .store
        .upsert_stats(game, "steam", &full, now)
        .unwrap();

    let answer = client
        .call("statsUpdated", stats("steam", json!({"new": 1})))
        .await;
    assert_eq!(
        answer["error"]["data"]["code"], "ipc.tooManyStats",
        "{answer}"
    );
    let held = engine.game_stats(game).await.unwrap();
    assert!(held.iter().all(|s| s.name != "new"));
    rig.exit(70);
    engine.shutdown().await;
}

#[test]
fn a_run_may_use_so_many_stat_names_on_a_platform_and_no_more() {
    let runs = Runs::new(std::time::Duration::ZERO);
    let (game, token) = (Uuid::new_v4(), Token::new("first"));
    let names: Vec<String> = (0..MAX_STAT_NAMES).map(|n| n.to_string()).collect();
    assert!(runs.admit_stats(game, &token, "steam", names.iter()));
    let more = ["0".to_owned(), "one more".to_owned()];
    assert!(!runs.admit_stats(game, &token, "steam", more.iter()));
    assert!(runs.admit_stats(game, &token, "steam", more[..1].iter()));
    assert!(runs.admit_stats(game, &token, "gog", more.iter()));
}

#[tokio::test]
async fn stats_the_store_refuses_later_are_logged() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let full: BTreeMap<String, Number> = (0..MAX_STAT_NAMES)
        .map(|n| (n.to_string(), Number::from(n)))
        .collect();
    rig.bed
        .store()
        .upsert_stats(game, "steam", &full, Utc::now())
        .unwrap();
    let engine = rig.open().await;
    let mut events = engine.subscribe();
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;

    let answer = client
        .call("statsUpdated", stats("steam", json!({"0": 1})))
        .await;
    assert_eq!(answer["result"], json!({}), "{answer}");
    let pending = stats("steam", json!({"brandNew": 1}));
    let answer = client.call("statsUpdated", pending).await;
    assert_eq!(answer["result"], json!({}), "{answer}");

    let refused = |e: &EngineEvent| matches!(e, EngineEvent::Diagnostic { diagnostic } if diagnostic.code == "ipc.tooManyStats");
    let seen = until(&mut events, refused).await;
    let Some(EngineEvent::Diagnostic { diagnostic }) = seen.last() else {
        panic!("{seen:?}");
    };
    assert_eq!(diagnostic.game, Some(game));
    assert_eq!(diagnostic.level, lapis_domain::DiagnosticLevel::Warning);
    assert!(
        diagnostic.message.contains("steam"),
        "{}",
        diagnostic.message
    );
    let told_new = seen.iter().any(
        |e| matches!(e, EngineEvent::StatsUpdated { stats, .. } if stats.contains_key("brandNew")),
    );
    assert!(!told_new);
    let held = engine.game_stats(game).await.unwrap();
    assert!(held.iter().all(|s| s.name != "brandNew"));
    rig.exit(70);
    engine.shutdown().await;
}
