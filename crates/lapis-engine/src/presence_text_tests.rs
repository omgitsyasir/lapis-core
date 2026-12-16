//! `presence_text`: which provider answers, and what the cache does.

use std::collections::BTreeMap;
use std::time::Duration;

use chrono::Utc;
use lapis_domain::PresenceText;
use lapis_store::PresenceCacheRow;
use serde_json::{Value, json};

use super::{Provider, first_with_tokens};
use crate::PresenceTextDto;
use crate::test_presence::{ATLAS, Answer, BOREALIS, GAME, Lab, lab, lab_with, tokens};
use crate::test_remote::{run_for, run_until};

const SENTINEL: &str = "SENTINEL-p8-02";
const SECOND: Duration = Duration::from_secs(1);

async fn finished<T>(task: &tokio::task::JoinHandle<T>, span: Duration) -> bool {
    run_until(span, || async { task.is_finished() }).await
}

async fn ask(lab: &Lab, language: &str) -> Option<PresenceTextDto> {
    let (engine, language) = (lab.engine.clone(), language.to_owned());
    let task = tokio::spawn(async move { engine.presence_text(GAME, &language).await });
    assert!(finished(&task, Duration::from_secs(60)).await);
    task.await.unwrap().unwrap()
}

fn row_of(lab: &Lab, namespace: &str, external_id: &str) -> Option<PresenceCacheRow> {
    let inner = lab.engine.shared();
    inner
        .store
        .presence_text(namespace, external_id, "de")
        .unwrap()
}

fn put(lab: &Lab, ago_ms: i64, max_age: u64, text: &str) {
    let tokens = BTreeMap::from([("title".to_owned(), text.to_owned())]);
    let document = PresenceText {
        format: "template".into(),
        language: "de".into(),
        tokens,
        fallback: None,
        fetched_at_ms: 5,
        max_age_seconds: max_age,
    };
    let row = PresenceCacheRow {
        provider: "example".into(),
        external_id: "70".into(),
        language: "de".into(),
        text: document,
        stored_at_ms: Utc::now().timestamp_millis() - ago_ms,
        max_age_seconds: max_age,
    };
    lab.engine.shared().store.put_presence_text(&row).unwrap();
}

fn provider(namespace: &str, extension: &str, external_id: &str) -> Provider {
    Provider {
        namespace: namespace.into(),
        extension_id: extension.into(),
        external_id: external_id.into(),
    }
}

async fn first(lab: &Lab, list: Vec<Provider>) -> Option<PresenceTextDto> {
    let inner = lab.engine.shared();
    let task = tokio::spawn(async move { first_with_tokens(&inner, list, "de").await });
    assert!(finished(&task, Duration::from_secs(60)).await);
    task.await.unwrap()
}

#[tokio::test(start_paused = true)]
async fn the_first_provider_with_tokens_wins_over_an_earlier_empty_one() {
    let lab = lab().await;
    lab.providers.set(
        ATLAS,
        Answer::Result(json!({"format": "t", "language": "de"})),
    );
    lab.providers
        .set(BOREALIS, Answer::Result(tokens("de", "Zwei")));
    let both = vec![
        provider("example", ATLAS, "70"),
        provider("other", BOREALIS, "x"),
    ];
    let found = first(&lab, both).await.unwrap();
    assert_eq!(
        (found.provider.as_str(), found.tokens["title"].as_str()),
        ("other", "Zwei")
    );
    // The empty answer was stored as a negative result.
    assert!(
        row_of(&lab, "example", "70")
            .unwrap()
            .text
            .tokens
            .is_empty()
    );
}

#[tokio::test(start_paused = true)]
async fn a_provider_without_the_method_is_skipped_and_nothing_is_cached_for_it() {
    let lab = lab().await;
    lab.providers.set(ATLAS, Answer::Unsupported);
    lab.providers
        .set(BOREALIS, Answer::Result(tokens("de", "Zwei")));
    let both = vec![
        provider("example", ATLAS, "70"),
        provider("other", BOREALIS, "x"),
    ];
    let found = first(&lab, both).await.unwrap();
    assert_eq!(found.provider, "other");
    assert!(row_of(&lab, "example", "70").is_none());
}

#[tokio::test(start_paused = true)]
async fn a_provider_is_asked_for_the_external_id_and_the_language() {
    let lab = lab().await;
    lab.providers
        .set(ATLAS, Answer::Result(tokens("de", "Eins")));
    let found = ask(&lab, "de").await.unwrap();
    assert_eq!(found.provider, "example");
    assert_eq!(found.fetched_at_ms, 1_700_000_000_000);
    let asked = lab.providers.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].1["externalId"], "70");
    assert_eq!(asked[0].1["language"], "de");
    assert_eq!(asked[0].1["capability"], "metadata:example");
}

#[tokio::test(start_paused = true)]
async fn a_first_fetch_is_waited_for_ten_seconds_and_then_fills_the_cache() {
    let lab = lab().await;
    lab.providers.set(
        ATLAS,
        Answer::After(Duration::from_secs(15), tokens("de", "Spaet")),
    );
    let (engine, calls) = (lab.engine.clone(), lab.providers.clone());
    let task = tokio::spawn(async move { engine.presence_text(GAME, "de").await });
    assert!(finished(&task, Duration::from_secs(12)).await);
    assert!(task.await.unwrap().unwrap().is_none());
    assert!(row_of(&lab, "example", "70").is_none());

    assert!(
        run_until(Duration::from_secs(10), || async {
            row_of(&lab, "example", "70").is_some()
        })
        .await
    );
    let found = ask(&lab, "de").await.unwrap();
    assert_eq!(found.tokens["title"], "Spaet");
    assert_eq!(calls.spawns(ATLAS), 1);
}

#[tokio::test(start_paused = true)]
async fn two_calls_at_once_make_one_fetch() {
    let lab = lab().await;
    lab.providers
        .set(ATLAS, Answer::After(SECOND, tokens("de", "Eins")));
    let tasks: Vec<_> = (0..2)
        .map(|_| {
            let engine = lab.engine.clone();
            tokio::spawn(async move { engine.presence_text(GAME, "de").await })
        })
        .collect();
    for task in tasks {
        assert!(finished(&task, Duration::from_secs(30)).await);
        assert!(task.await.unwrap().unwrap().is_some());
    }
    assert_eq!(lab.providers.spawns(ATLAS), 1);
}

#[tokio::test(start_paused = true)]
async fn a_fresh_row_is_served_without_a_fetch_and_the_language_ignores_case() {
    let lab = lab().await;
    put(&lab, 1000, 3600, "Gespeichert");
    assert_eq!(
        ask(&lab, "de").await.unwrap().tokens["title"],
        "Gespeichert"
    );
    assert_eq!(
        ask(&lab, "DE").await.unwrap().tokens["title"],
        "Gespeichert"
    );
    assert_eq!(lab.providers.spawns(ATLAS), 0);
}

#[tokio::test(start_paused = true)]
async fn an_expired_row_is_served_at_once_and_refreshed_once() {
    let lab = lab().await;
    put(&lab, 7_200_000, 3600, "Alt");
    lab.providers
        .set(ATLAS, Answer::After(SECOND, tokens("de", "Neu")));
    assert_eq!(ask(&lab, "de").await.unwrap().tokens["title"], "Alt");
    assert_eq!(ask(&lab, "de").await.unwrap().tokens["title"], "Alt");
    run_for(Duration::from_secs(5)).await;
    assert_eq!(lab.providers.spawns(ATLAS), 1);
    assert_eq!(
        row_of(&lab, "example", "70").unwrap().text.tokens["title"],
        "Neu"
    );
    assert_eq!(ask(&lab, "de").await.unwrap().tokens["title"], "Neu");
    assert_eq!(lab.providers.spawns(ATLAS), 1);
}

#[tokio::test(start_paused = true)]
async fn a_failed_refresh_keeps_the_stale_row() {
    let lab = lab().await;
    put(&lab, 7_200_000, 3600, "Alt");
    lab.providers.set(ATLAS, Answer::Fails);
    assert_eq!(ask(&lab, "de").await.unwrap().tokens["title"], "Alt");
    run_for(Duration::from_secs(2)).await;
    assert_eq!(lab.providers.spawns(ATLAS), 1);
    let kept = row_of(&lab, "example", "70").unwrap();
    assert_eq!(kept.text.tokens["title"], "Alt");
    assert_eq!(ask(&lab, "de").await.unwrap().tokens["title"], "Alt");
}

#[tokio::test(start_paused = true)]
async fn an_over_limit_answer_is_cached_as_a_negative_result() {
    let lab = lab().await;
    let long = "x".repeat(1025);
    let mut answer = tokens("de", &long);
    answer["maxAgeSeconds"] = json!(600);
    lab.providers.set(ATLAS, Answer::Result(answer));
    assert!(ask(&lab, "de").await.is_none());
    let row = row_of(&lab, "example", "70").unwrap();
    assert!(row.text.tokens.is_empty());
    assert_eq!(row.max_age_seconds, 600);
    assert!(ask(&lab, "de").await.is_none());
    assert_eq!(lab.providers.spawns(ATLAS), 1);
}

#[tokio::test(start_paused = true)]
async fn the_max_age_is_capped_at_seven_days() {
    let lab = lab().await;
    let mut answer = tokens("de", "Eins");
    answer["maxAgeSeconds"] = json!(99_999_999);
    lab.providers.set(ATLAS, Answer::Result(answer));
    assert_eq!(ask(&lab, "de").await.unwrap().max_age_seconds, 7 * 86_400);
    assert_eq!(
        row_of(&lab, "example", "70").unwrap().max_age_seconds,
        7 * 86_400
    );
}

#[tokio::test(start_paused = true)]
async fn a_secret_of_the_provider_never_reaches_the_answer_or_the_row() {
    let lab = lab_with(|m| {
        m["schemaVersion"] = json!(2);
        m["configSchema"] = json!({"type": "object", "properties": {
            "apiKey": {"type": "string", "format": "secret"}}});
    })
    .await;
    lab.engine
        .set_extension_config(ATLAS, json!({"apiKey": SENTINEL}))
        .await
        .unwrap();
    let hosted = json!({"clientId": "host-p8-02"})
        .as_object()
        .unwrap()
        .clone();
    lab.engine
        .set_extension_host_params(ATLAS, hosted)
        .await
        .unwrap();
    let text = format!("a {SENTINEL} b host-p8-02");
    lab.providers
        .set(ATLAS, Answer::Result(tokens("de", &text)));
    let found = ask(&lab, "de").await.unwrap();
    assert_eq!(found.tokens["title"], "a *** b ***");
    let row = row_of(&lab, "example", "70").unwrap();
    for shown in [
        serde_json::to_string(&found).unwrap(),
        serde_json::to_string(&row.text).unwrap(),
    ] {
        assert!(!shown.contains(SENTINEL) && !shown.contains("host-p8-02"));
    }
}

#[tokio::test(start_paused = true)]
async fn an_unknown_game_and_a_bad_tag_are_refused() {
    let lab = lab().await;
    let missing = lab
        .engine
        .presence_text(uuid::Uuid::from_u128(9), "de")
        .await;
    assert_eq!(missing.unwrap_err().code, "game.notFound");
    let bad = lab.engine.presence_text(GAME, "not a tag").await;
    assert_eq!(bad.unwrap_err().code, "engine.invalidLanguageTag");
    let none: Option<Value> = None;
    assert!(none.is_none() && lab.providers.spawns(ATLAS) == 0);
}
