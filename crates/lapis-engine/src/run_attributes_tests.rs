use std::collections::BTreeMap;

use lapis_domain::{DiagnosticFilter, GameState};
use serde_json::json;
use tokio::sync::broadcast::Receiver;

use super::*;
use crate::test_support::{Bed, request, until};
use crate::{EngineEvent, LaunchRequestDto};

const SENTINEL: &str = "SENTINEL-value-7f3a";

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn changes(pairs: &[(&str, Option<&str>)]) -> BTreeMap<String, Option<String>> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.map(str::to_owned)))
        .collect()
}

/// The attribute events up to and including the one that sets `fence`, which a test sends
/// last so that anything sent earlier must already be in.
async fn events_until_fence(
    engine: &LapisEngine,
    events: &mut Receiver<EngineEvent>,
    game_id: Uuid,
) -> Vec<EngineEvent> {
    engine
        .set_run_attributes(game_id, changes(&[("fence", Some("1"))]))
        .await
        .unwrap();
    let seen = until(events, |e| {
        matches!(e, EngineEvent::RunAttributesChanged { attributes, .. }
            if attributes.contains_key("fence"))
    })
    .await;
    seen.into_iter()
        .filter(|e| matches!(e, EngineEvent::RunAttributesChanged { .. }))
        .collect()
}

async fn launched(attributes: &[(&str, &str)]) -> (Bed, LapisEngine, Uuid) {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let request = LaunchRequestDto {
        attributes: map(attributes),
        ..request(id)
    };
    engine.launch(request).await.unwrap();
    (bed, engine, id)
}

#[tokio::test]
async fn a_launch_with_attributes_can_read_them_back() {
    let (bed, engine, id) = launched(&[("private", "true")]).await;

    assert_eq!(
        engine.run_attributes(id).await.unwrap(),
        map(&[("private", "true")])
    );

    bed.runner.exit(0);
    engine.shutdown().await;
}

#[tokio::test]
async fn changes_return_the_whole_map_and_emit_one_event_each() {
    let (bed, engine, id) = launched(&[("a", "1")]).await;
    let mut events = engine.subscribe();

    let added = engine
        .set_run_attributes(id, changes(&[("b", Some("2"))]))
        .await
        .unwrap();
    assert_eq!(added, map(&[("a", "1"), ("b", "2")]));
    let removed = engine
        .set_run_attributes(id, changes(&[("a", None)]))
        .await
        .unwrap();
    assert_eq!(removed, map(&[("b", "2")]));
    // Nothing changes: no event.
    engine
        .set_run_attributes(id, changes(&[("b", Some("2")), ("zz", None)]))
        .await
        .unwrap();

    let seen = events_until_fence(&engine, &mut events, id).await;
    let run_id = live_run_id(&engine, id).await;
    let all = |pairs: &[(&str, &str)]| EngineEvent::RunAttributesChanged {
        game_id: id,
        run_id,
        attributes: map(pairs),
    };
    assert_eq!(
        seen,
        [
            all(&[("a", "1"), ("b", "2")]),
            all(&[("b", "2")]),
            all(&[("b", "2"), ("fence", "1")]),
        ]
    );

    bed.runner.exit(0);
    engine.shutdown().await;
}

async fn live_run_id(engine: &LapisEngine, game_id: Uuid) -> Uuid {
    live_run(engine.inner(), game_id).unwrap().run_id
}

#[tokio::test]
async fn invalid_changes_name_their_paths_and_change_nothing() {
    let (bed, engine, id) = launched(&[("a", "1")]).await;
    let mut events = engine.subscribe();

    let bad_key = engine
        .set_run_attributes(id, changes(&[("Bad", Some("x")), ("ok", Some("y"))]))
        .await
        .unwrap_err();
    assert_eq!(bad_key.code, "run.invalidAttribute");
    assert_eq!(bad_key.data, Some(json!({"paths": ["/Bad"]})));
    assert!(!bad_key.message.contains("Bad"));

    let long = "x".repeat(257);
    let bad_value = engine
        .set_run_attributes(id, changes(&[("big", Some(&long))]))
        .await
        .unwrap_err();
    assert_eq!(bad_value.data, Some(json!({"paths": ["/big"]})));

    let escaped = engine
        .set_run_attributes(id, changes(&[("a/b", None)]))
        .await
        .unwrap_err();
    assert_eq!(escaped.data, Some(json!({"paths": ["/a~1b"]})));

    let many: Vec<(String, Option<&str>)> = (0..32).map(|i| (format!("k{i}"), Some("v"))).collect();
    let many = many
        .iter()
        .map(|(k, v)| (k.clone(), v.map(str::to_owned)))
        .collect();
    let too_many = engine.set_run_attributes(id, many).await.unwrap_err();
    assert_eq!(too_many.code, "run.invalidAttribute");
    assert_eq!(
        too_many.data.unwrap()["paths"].as_array().unwrap().len(),
        32
    );

    assert_eq!(engine.run_attributes(id).await.unwrap(), map(&[("a", "1")]));
    let seen = events_until_fence(&engine, &mut events, id).await;
    assert_eq!(seen.len(), 1, "only the fence: {seen:?}");

    bed.runner.exit(0);
    engine.shutdown().await;
}

#[tokio::test]
async fn invalid_launch_attributes_are_refused_with_paths_under_attributes() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let bad = LaunchRequestDto {
        attributes: map(&[("Bad/key~", SENTINEL)]),
        ..request(id)
    };

    let refused = engine.launch(bad).await.unwrap_err();

    assert_eq!(refused.code, "run.invalidAttribute");
    assert_eq!(
        refused.data,
        Some(json!({"paths": ["/attributes/Bad~1key~0"]}))
    );
    assert!(bed.runner.specs().is_empty());
    let game = engine.game(id).await.unwrap().unwrap();
    assert_eq!(game.state, GameState::Installed);
    let logged = engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    let text = serde_json::to_string(&logged).unwrap();
    assert!(!text.contains(SENTINEL));
    assert!(!refused.message.contains(SENTINEL));
    engine.shutdown().await;
}

#[tokio::test]
async fn a_value_never_reaches_a_diagnostic_or_an_error_message() {
    let (bed, engine, id) = launched(&[("a", SENTINEL)]).await;
    let long = format!("{SENTINEL}{}", "x".repeat(300));
    let refused = engine
        .set_run_attributes(id, changes(&[("a", Some(&long))]))
        .await
        .unwrap_err();
    assert!(!format!("{refused:?}").contains(SENTINEL));

    bed.runner.exit(0);
    engine.shutdown().await;
    let (engine, _) = bed.open().await;
    let logged = engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    assert!(!serde_json::to_string(&logged).unwrap().contains(SENTINEL));
    engine.shutdown().await;
}

#[tokio::test]
async fn a_game_that_is_not_running_has_no_attributes() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;

    let read = engine.run_attributes(id).await.unwrap_err();
    assert_eq!(read.code, "game.notRunning");
    let set = engine
        .set_run_attributes(id, changes(&[("a", Some("1"))]))
        .await
        .unwrap_err();
    assert_eq!(set.code, "game.notRunning");

    let mut events = engine.subscribe();
    engine.launch(request(id)).await.unwrap();
    bed.runner.exit(0);
    until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;
    assert_eq!(
        engine.run_attributes(id).await.unwrap_err().code,
        "game.notRunning"
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn the_accessors_agree_with_the_event_run_id() {
    let (bed, engine, id) = launched(&[]).await;
    let other = bed.game(71);
    let mut events = engine.subscribe();
    engine
        .set_run_attributes(id, changes(&[("a", Some("1"))]))
        .await
        .unwrap();
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::RunAttributesChanged { .. })
    })
    .await;
    let Some(EngineEvent::RunAttributesChanged { run_id, .. }) = seen.last() else {
        panic!("no event");
    };

    let inner = engine.inner();
    let run = live_run(inner, id).unwrap();
    assert_eq!(run.run_id, *run_id);
    assert_eq!(run.game_id, id);
    assert_eq!(live_runs(inner), [run]);
    assert!(live_run(inner, other).is_none());

    bed.runner.exit(0);
    engine.shutdown().await;
}
