//! `setRunAttribute`, `sessionInfo.attributes`, `runAttributesChanged` and `hello.protocolMinor`
//! over the real IPC, with a game's end of the connection.

use std::collections::BTreeMap;

use lapis_rpc::types::PROTOCOL_MINOR;
use serde_json::{Value, json};

use super::*;
use crate::test_ipc::{Client, Rig, Told};
use crate::test_support::until;
use crate::{EngineEvent, LapisEngine, LaunchRequestDto};

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    let owned = |(k, v): &(&str, &str)| ((*k).to_owned(), (*v).to_owned());
    pairs.iter().map(owned).collect()
}

fn set(key: &str, value: Option<&str>) -> Value {
    json!({"key": key, "value": value})
}

fn changes(pairs: &[(&str, Option<&str>)]) -> BTreeMap<String, Option<String>> {
    let owned = |(k, v): &(&str, Option<&str>)| ((*k).to_owned(), v.map(str::to_owned));
    pairs.iter().map(owned).collect()
}

/// Launches `game` with `attributes`, and returns what the game was told.
async fn launch_with(
    rig: &Rig,
    engine: &LapisEngine,
    game: Uuid,
    attributes: &[(&str, &str)],
) -> Told {
    let request = LaunchRequestDto {
        game_id: game,
        attributes: map(attributes),
        ..Default::default()
    };
    engine.launch(request).await.unwrap();
    let spec = rig.runner.specs().pop().unwrap();
    Told {
        endpoint: spec.env["LAPIS_IPC_ENDPOINT"].clone(),
        token: spec.env["LAPIS_IPC_TOKEN"].clone(),
    }
}

/// The `attributes` of a `runAttributesChanged` or of a result.
fn attributes_of(value: &Value) -> Value {
    value["params"]["attributes"].clone()
}

#[tokio::test]
async fn hello_says_the_engine_speaks_minor_three() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::connect(&run.endpoint).await;
    let answer = client.call("hello", json!({"token": run.token})).await;
    assert_eq!(
        answer["result"]["protocolMinor"], PROTOCOL_MINOR,
        "{answer}"
    );
    assert_eq!(PROTOCOL_MINOR, 4);
    engine.shutdown().await;
}

#[tokio::test]
async fn session_info_always_carries_the_attributes_even_when_there_are_none() {
    let rig = Rig::new();
    let (plain, private) = (rig.bed.game(70), rig.bed.game(80));
    let engine = rig.open().await;
    let run = rig.launch(&engine, plain).await;
    let mut client = Client::hello(&run).await;

    let answer = client.call("sessionInfo", json!({})).await;
    let wire = answer["result"].to_string();
    assert!(wire.contains(r#""attributes":{}"#), "{wire}");

    let run = launch_with(&rig, &engine, private, &[("private", "true")]).await;
    let mut client = Client::hello(&run).await;
    let answer = client.call("sessionInfo", json!({})).await;
    assert_eq!(answer["result"]["attributes"], json!({"private": "true"}));
    engine.shutdown().await;
}

#[tokio::test]
async fn every_connection_of_the_run_hears_a_change_once_and_the_host_too() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let mut events = engine.subscribe();
    let run = rig.launch(&engine, game).await;
    let mut caller = Client::hello(&run).await;
    let mut other = Client::hello(&run).await;

    let answer = caller
        .call("setRunAttribute", set("private", Some("true")))
        .await;
    assert_eq!(answer["result"], json!({"attributes": {"private": "true"}}));
    for client in [&mut caller, &mut other] {
        let told = client.told("runAttributesChanged").await;
        assert_eq!(attributes_of(&told), json!({"private": "true"}), "{told}");
    }
    let changed = |e: &EngineEvent| matches!(e, EngineEvent::RunAttributesChanged { .. });
    let seen = until(&mut events, changed).await;
    let Some(EngineEvent::RunAttributesChanged {
        game_id,
        run_id,
        attributes,
    }) = seen.last()
    else {
        panic!("{seen:?}");
    };
    assert_eq!(*game_id, game);
    assert_eq!(attributes, &map(&[("private", "true")]));
    let live = crate::run_attributes::live_run(engine.inner(), game).unwrap();
    assert_eq!(live.run_id, *run_id);

    // The same value again answers the map and tells nobody.
    let again = caller
        .call("setRunAttribute", set("private", Some("true")))
        .await;
    assert_eq!(again["result"], json!({"attributes": {"private": "true"}}));
    // A removal with null is the next thing anyone hears, and the host's only other event.
    let gone = caller.call("setRunAttribute", set("private", None)).await;
    assert_eq!(gone["result"], json!({"attributes": {}}));
    for client in [&mut caller, &mut other] {
        let told = client.told("runAttributesChanged").await;
        assert_eq!(
            attributes_of(&told),
            json!({}),
            "no second notice for a no-op"
        );
    }
    let seen = until(&mut events, changed).await;
    let events: Vec<_> = seen.iter().filter(|e| changed(e)).collect();
    assert_eq!(events.len(), 1, "{events:?}");
    engine.shutdown().await;
}

#[tokio::test]
async fn a_removal_with_null_works_end_to_end_and_an_absent_value_reads_the_same() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let run = launch_with(&rig, &engine, game, &[("private", "true"), ("mode", "a")]).await;
    let mut client = Client::hello(&run).await;

    client.send("setRunAttribute", set("private", None)).await;
    let told = client.told("runAttributesChanged").await;
    assert_eq!(attributes_of(&told), json!({"mode": "a"}));
    let info = client.call("sessionInfo", json!({})).await;
    assert_eq!(info["result"]["attributes"], json!({"mode": "a"}));

    // No `value` at all is a removal too.
    client.call("setRunAttribute", json!({"key": "mode"})).await;
    let info = client.call("sessionInfo", json!({})).await;
    assert_eq!(info["result"]["attributes"], json!({}));
    engine.shutdown().await;
}

#[tokio::test]
async fn what_breaks_the_rules_is_run_invalid_attribute_with_a_path_and_changes_nothing() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let run = launch_with(&rig, &engine, game, &[("keep", "1")]).await;
    let mut client = Client::hello(&run).await;

    let refused = |answer: &Value, path: &str| {
        assert_eq!(answer["error"]["code"], -32000, "{answer}");
        assert_eq!(
            answer["error"]["message"], "run.invalidAttribute",
            "{answer}"
        );
        assert_eq!(answer["error"]["data"]["code"], "run.invalidAttribute");
        assert_eq!(answer["error"]["data"]["paths"], json!([path]), "{answer}");
    };
    let bad_key = client
        .call("setRunAttribute", set("Private", Some("x")))
        .await;
    refused(&bad_key, "/key");
    let long = "v".repeat(257);
    let bad_value = client.call("setRunAttribute", set("ok", Some(&long))).await;
    refused(&bad_value, "/value");
    let fits = "v".repeat(256);
    let fine = client
        .call("setRunAttribute", set("fits", Some(&fits)))
        .await;
    assert!(fine["result"].is_object(), "{fine}");

    // Up to 32; the 33rd is refused at its key.
    let rest: Vec<(String, String)> = (0..30).map(|n| (format!("k{n}"), "v".into())).collect();
    let rest: Vec<_> = rest
        .iter()
        .map(|(k, v)| (k.as_str(), Some(v.as_str())))
        .collect();
    engine
        .set_run_attributes(game, changes(&rest))
        .await
        .unwrap();
    let many = client
        .call("setRunAttribute", set("one", Some("more")))
        .await;
    refused(&many, "/key");

    let held = engine.run_attributes(game).await.unwrap();
    assert_eq!(held.len(), 32);
    assert!(!held.contains_key("Private") && !held.contains_key("one"));
    assert_eq!(held["keep"], "1");
    engine.shutdown().await;
}

#[tokio::test]
async fn a_host_change_reaches_the_connections_of_the_run() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;

    engine
        .set_run_attributes(game, changes(&[("host", Some("1"))]))
        .await
        .unwrap();
    let told = client.told("runAttributesChanged").await;
    assert_eq!(attributes_of(&told), json!({"host": "1"}));
    engine.shutdown().await;
}

#[tokio::test]
async fn another_runs_connections_hear_nothing_of_this_run() {
    let rig = Rig::new();
    let (first, second) = (rig.bed.game(70), rig.bed.game(80));
    let engine = rig.open().await;
    let one = rig.launch(&engine, first).await;
    let two = rig.launch(&engine, second).await;
    let (mut a, mut b) = (Client::hello(&one).await, Client::hello(&two).await);

    let answer = a
        .call("setRunAttribute", set("private", Some("true")))
        .await;
    assert!(answer["result"].is_object(), "{answer}");
    a.told("runAttributesChanged").await;
    engine
        .set_run_attributes(second, changes(&[("mine", Some("2"))]))
        .await
        .unwrap();
    // The first thing the other run hears is its own change.
    let told = b.told("runAttributesChanged").await;
    assert_eq!(attributes_of(&told), json!({"mine": "2"}), "{told}");
    engine.shutdown().await;
}

#[tokio::test]
async fn once_the_run_is_over_set_run_attribute_is_ipc_run_over() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;
    rig.exit(70);
    client.rest().await;
    crate::test_poll::eventually("the run to end", || async {
        engine
            .inner()
            .store
            .list_open_sessions()
            .unwrap()
            .is_empty()
    })
    .await;

    let params = SetRunAttributeParams {
        key: "private".into(),
        value: Some("true".into()),
    };
    let over = set_run_attribute(engine.inner(), game, params).await;
    assert_eq!(over, Err(Refusal::RUN_OVER));
    engine.shutdown().await;
}
