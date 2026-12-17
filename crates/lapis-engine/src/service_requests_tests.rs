//! A `Service`'s requests: which are answered, which are refused, and how often.

use std::time::Duration;

use serde_json::{Value, json};

use crate::test_remote::{run_for, run_until};
use crate::test_service::Rig;
use crate::test_support::wait_until;

const MISSING: &str = "00000000-0000-0000-0000-0000000000aa";

fn code_of(answer: &Value) -> Value {
    answer["error"]["code"].clone()
}

fn data_code(answer: &Value) -> Value {
    answer["error"]["data"]["code"].clone()
}

async fn answered(rig: &Rig, id: &str) -> Value {
    wait_until(|| rig.sidecar.answer_of(id).is_some()).await;
    rig.sidecar.answer_of(id).unwrap()
}

#[tokio::test]
async fn without_the_library_permission_a_request_is_method_not_found() {
    let rig = Rig::new().await;
    wait_until(|| rig.running()).await;
    rig.sidecar.ask("a", "getGame", json!({"gameId": MISSING}));
    rig.sidecar.ask(
        "b",
        "getPresenceText",
        json!({"gameId": MISSING, "language": "en"}),
    );
    assert_eq!(code_of(&answered(&rig, "a").await), -32601);
    assert_eq!(code_of(&answered(&rig, "b").await), -32601);
}

#[tokio::test]
async fn an_unknown_method_is_method_not_found_even_with_the_permission() {
    let rig = Rig::library(|_| {}).await;
    wait_until(|| rig.running()).await;
    rig.sidecar.ask("a", "getEverything", json!({}));
    let answer = answered(&rig, "a").await;
    assert_eq!(code_of(&answer), -32601);
    assert_eq!(answer["id"], "a");
}

#[tokio::test]
async fn params_that_are_missing_or_of_the_wrong_type_are_invalid_params() {
    let rig = Rig::library(|_| {}).await;
    wait_until(|| rig.running()).await;
    rig.sidecar.ask("none", "getGame", json!({}));
    rig.sidecar.ask("type", "getGame", json!({"gameId": 7}));
    rig.sidecar
        .ask("text", "getGame", json!({"gameId": "nope"}));
    rig.sidecar
        .ask("lang", "getPresenceText", json!({"gameId": MISSING}));
    for id in ["none", "type", "text", "lang"] {
        assert_eq!(code_of(&answered(&rig, id).await), -32602, "{id}");
    }
}

#[tokio::test]
async fn an_unknown_game_and_a_bad_language_fail_with_the_engines_codes() {
    let rig = Rig::library(|_| {}).await;
    wait_until(|| rig.running()).await;
    rig.sidecar.ask("g", "getGame", json!({"gameId": MISSING}));
    let both = json!({"gameId": MISSING, "language": "not a tag"});
    rig.sidecar.ask("l", "getPresenceText", both);
    let game = answered(&rig, "g").await;
    assert_eq!(
        (code_of(&game), data_code(&game)),
        (json!(-32000), json!("game.notFound"))
    );
    let language = answered(&rig, "l").await;
    assert_eq!(data_code(&language), "engine.invalidLanguageTag");
}

#[tokio::test(start_paused = true)]
async fn the_21st_request_in_a_second_is_rate_limited_and_the_next_second_is_free() {
    let rig = Rig::library(|_| {}).await;
    run_until(Duration::from_secs(60), || async { rig.running() }).await;
    for n in 0..21 {
        rig.sidecar.ask(&format!("r{n}"), "getGame", json!({}));
    }
    let all = |rig: &Rig| (0..21).all(|n| rig.sidecar.answer_of(&format!("r{n}")).is_some());
    assert!(run_until(Duration::from_secs(1), || async { all(&rig) }).await);
    // Requests are handled concurrently, so which one is the 21st to reach the limit is not
    // fixed: exactly 20 are answered and exactly one is refused.
    let answers: Vec<_> = (0..21)
        .map(|n| rig.sidecar.answer_of(&format!("r{n}")).unwrap())
        .collect();
    let limited = answers
        .iter()
        .filter(|a| data_code(a) == "extension.rateLimited")
        .count();
    let answered = answers.iter().filter(|a| code_of(a) == -32602).count();
    assert_eq!((answered, limited), (20, 1));

    run_for(Duration::from_secs(1)).await;
    rig.sidecar.ask("later", "getGame", json!({}));
    let seen = run_until(Duration::from_secs(1), || async {
        rig.sidecar.answer_of("later").is_some()
    })
    .await;
    assert!(seen);
    assert_eq!(code_of(&rig.sidecar.answer_of("later").unwrap()), -32602);
}
