use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};

use crate::test_refresh::{Describers, PROVIDER, Script, open};
use crate::test_support::Bed;
use crate::{LapisEngine, TagKind};

fn params(sidecars: &Describers, index: usize) -> Value {
    sidecars.requests.lock().unwrap()[index].clone()
}

fn method(sidecars: &Describers, index: usize) -> String {
    sidecars.methods.lock().unwrap()[index].clone()
}

fn candidates() -> Value {
    json!({"candidates": [
        {"canonicalId": "steam:70", "title": "Half-Life", "releaseYear": 1998, "tags": ["FPS"],
         "artwork": {"capsuleUrl": "https://example.invalid/70.jpg"}},
        {"canonicalId": "steam:220", "title": "Half-Life 2"},
        {"canonicalId": "gog:1", "title": "Elsewhere"},
        {"canonicalId": "steam:300", "title": "Bad art",
         "artwork": {"coverUrl": "file:///etc/passwd", "heroUrl": "https://example.invalid/h.jpg"}},
    ]})
}

async fn engine_with(bed: &Bed, answer: Value) -> (LapisEngine, Arc<Describers>) {
    let sidecars = Arc::new(Describers::default());
    let engine = open(bed, &sidecars).await;
    sidecars.answer(answer, &[]);
    (engine, sidecars)
}

#[tokio::test]
async fn a_search_marks_the_games_the_library_has() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, sidecars) = engine_with(&bed, candidates()).await;

    let result = engine.search_games("Steam", "  half  ", 20).await.unwrap();

    assert_eq!(result.provider, PROVIDER);
    assert_eq!(method(&sidecars, 0), "search");
    let sent = params(&sidecars, 0);
    assert_eq!(sent["protocolVersion"], 1);
    assert_eq!(sent["capability"], "metadata:steam");
    assert_eq!(sent["query"], "half");
    assert_eq!(sent["limit"], 20);
    assert_eq!(sent["language"], "en");
    assert!(std::path::Path::new(sent["dataDir"].as_str().unwrap()).is_absolute());

    let titles: Vec<_> = result
        .candidates
        .iter()
        .map(|c| c.candidate.title.as_str())
        .collect();
    assert_eq!(
        titles,
        ["Half-Life", "Half-Life 2", "Bad art"],
        "gog:1 is dropped"
    );
    let marks: Vec<_> = result.candidates.iter().map(|c| c.in_library).collect();
    assert_eq!(marks, [Some(id), None, None]);
    let bad = &result.candidates[2].candidate.artwork;
    assert_eq!(bad.cover_url, None);
    assert_eq!(
        bad.hero_url.as_deref(),
        Some("https://example.invalid/h.jpg")
    );

    let json = serde_json::to_value(&result.candidates[0]).unwrap();
    assert_eq!(json["canonicalId"], "steam:70");
    assert_eq!(json["inLibrary"], id.to_string());
    assert_eq!(
        json["artwork"]["capsuleUrl"],
        "https://example.invalid/70.jpg"
    );
    assert_eq!(sidecars.spawns.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn the_tag_catalog_comes_from_a_discover() {
    let bed = Bed::new();
    let answer = json!({"groups": [
        {"id": "moods", "title": "Moods", "kind": "mood",
         "tags": [{"id": "cozy", "name": "Cozy", "gameCount": 3}]},
        {"id": "x", "title": "X", "kind": "weird", "tags": [{"id": "t", "name": "T"}]},
    ]});
    let (engine, sidecars) = engine_with(&bed, answer).await;

    let catalog = engine.discover_tags("steam").await.unwrap();

    assert_eq!(catalog.provider, PROVIDER);
    assert_eq!(catalog.groups.len(), 2);
    assert_eq!(catalog.groups[0].kind, TagKind::Mood);
    assert_eq!(catalog.groups[0].tags[0].game_count, Some(3));
    assert_eq!(catalog.groups[1].kind, TagKind::Other);
    assert_eq!(method(&sidecars, 0), "discover");
    let sent = params(&sidecars, 0);
    assert_eq!(sent["mode"], "tags");
    assert_eq!(sent["capability"], "metadata:steam");
    assert!(sent.get("tagId").is_none());
}

#[tokio::test]
async fn a_tag_lists_its_games() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, sidecars) = engine_with(&bed, candidates()).await;

    let result = engine.list_by_tag("steam", "genre:rpg", 10).await.unwrap();

    assert_eq!(result.candidates.len(), 3);
    assert_eq!(result.candidates[0].in_library, Some(id));
    assert_eq!(method(&sidecars, 0), "discover");
    let sent = params(&sidecars, 0);
    assert_eq!(sent["mode"], "byTag");
    assert_eq!(sent["tagId"], "genre:rpg");
    assert_eq!(sent["limit"], 10);
}

#[tokio::test]
async fn a_provider_that_does_not_know_the_methods_is_unsupported() {
    let bed = Bed::new();
    let (engine, sidecars) = engine_with(&bed, json!({})).await;
    sidecars.set(Script {
        result: json!({"code": -32601, "message": "Method not found"}),
        fails: true,
        ..Script::default()
    });

    let code = |error: crate::EngineError| error.code.to_owned();
    assert_eq!(
        code(engine.search_games("steam", "q", 5).await.unwrap_err()),
        "metadata.unsupported"
    );
    assert_eq!(
        code(engine.discover_tags("steam").await.unwrap_err()),
        "metadata.unsupported"
    );
    let by_tag = engine.list_by_tag("steam", "t", 5).await.unwrap_err();
    assert_eq!(code(by_tag), "metadata.unsupported");
}

#[tokio::test]
async fn no_provider_means_no_spawn() {
    let bed = Bed::new();
    let (engine, sidecars) = engine_with(&bed, candidates()).await;
    let code = |error: crate::EngineError| error.code.to_owned();

    assert_eq!(
        code(engine.search_games("gog", "q", 5).await.unwrap_err()),
        "metadata.noProvider"
    );
    assert_eq!(
        code(engine.discover_tags("gog").await.unwrap_err()),
        "metadata.noProvider"
    );
    assert_eq!(
        code(engine.list_by_tag("gog", "t", 5).await.unwrap_err()),
        "metadata.noProvider"
    );
    engine.set_enabled(PROVIDER, false).await.unwrap();
    assert_eq!(
        code(engine.search_games("steam", "q", 5).await.unwrap_err()),
        "metadata.noProvider"
    );
    assert_eq!(sidecars.spawns.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_bad_query_or_tag_is_refused_before_anything_starts() {
    let bed = Bed::new();
    let (engine, sidecars) = engine_with(&bed, candidates()).await;
    let code = |error: crate::EngineError| error.code.to_owned();

    for query in ["", "   ", &"x".repeat(201)] {
        let error = engine.search_games("steam", query, 5).await.unwrap_err();
        assert_eq!(code(error), "metadata.invalidQuery", "{}", query.len());
    }
    for tag in ["", "has space", "a/b", &"t".repeat(129)] {
        let error = engine.list_by_tag("steam", tag, 5).await.unwrap_err();
        assert_eq!(code(error), "metadata.invalidQuery", "{tag}");
    }
    assert_eq!(sidecars.spawns.load(Ordering::SeqCst), 0);
    engine
        .search_games("steam", &"x".repeat(200), 5)
        .await
        .unwrap();
}

#[tokio::test]
async fn limits_are_clamped_in_what_is_sent() {
    let bed = Bed::new();
    let (engine, sidecars) = engine_with(&bed, candidates()).await;

    engine.search_games("steam", "q", 0).await.unwrap();
    engine.search_games("steam", "q", 999).await.unwrap();
    engine.list_by_tag("steam", "t", 0).await.unwrap();
    engine.list_by_tag("steam", "t", 999).await.unwrap();

    let limits: Vec<_> = (0..4)
        .map(|n| params(&sidecars, n)["limit"].clone())
        .collect();
    assert_eq!(limits, [1, 50, 1, 50]);
}
