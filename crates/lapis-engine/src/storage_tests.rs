use std::sync::atomic::Ordering;

use crate::test_support::{Bed, until};
use crate::{EngineEvent, LapisEngine};

fn walks(engine: &LapisEngine) -> u32 {
    engine.shared().storage.walks.load(Ordering::SeqCst)
}

#[tokio::test]
async fn storage_usage_walks_once_and_then_serves_the_cache() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;

    let first = engine.storage_usage(false).await.unwrap();
    let second = engine.storage_usage(false).await.unwrap();

    assert_eq!(walks(&engine), 1);
    assert_eq!(first.measured_at, second.measured_at);
    assert_eq!(first, second);
    engine.shutdown().await;
}

#[tokio::test]
async fn refresh_walks_again() {
    let bed = Bed::new();
    bed.game(1);
    let (engine, _) = bed.open().await;
    let first = engine.storage_usage(false).await.unwrap();
    bed.put("data/cache/new", "twelve bytes");

    let second = engine.storage_usage(true).await.unwrap();

    assert_eq!(walks(&engine), 2);
    assert!(second.measured_at >= first.measured_at);
    assert_eq!(
        second.categories.library.bytes - first.categories.library.bytes,
        12
    );
    // What a refresh stored is what the next plain call serves.
    assert_eq!(engine.storage_usage(false).await.unwrap(), second);
    assert_eq!(walks(&engine), 2);
    engine.shutdown().await;
}

#[tokio::test]
async fn two_callers_at_once_share_one_walk() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;

    let (a, b) = tokio::join!(engine.storage_usage(true), engine.storage_usage(true));

    assert_eq!(walks(&engine), 1);
    assert_eq!(a.unwrap(), b.unwrap());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_finished_walk_emits_storage_usage_changed() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();

    let usage = engine.storage_usage(false).await.unwrap();
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::StorageUsageChanged { .. })
    })
    .await;

    assert_eq!(
        seen.last(),
        Some(&EngineEvent::StorageUsageChanged { usage })
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn storage_usage_changed_wire_shape() {
    let bed = Bed::new();
    bed.game(1);
    let (engine, _) = bed.open().await;
    let usage = engine.storage_usage(false).await.unwrap();

    let wire = serde_json::to_value(EngineEvent::StorageUsageChanged { usage }).unwrap();

    assert_eq!(wire["type"], "storageUsageChanged");
    let measured = wire["usage"]["measuredAt"].as_str().unwrap();
    assert!(chrono::DateTime::parse_from_rfc3339(measured).is_ok());
    let categories = &wire["usage"]["categories"];
    for name in [
        "games",
        "snapshots",
        "transfers",
        "extensions",
        "media",
        "library",
    ] {
        assert!(categories[name]["bytes"].is_u64(), "{name}.bytes");
        assert!(categories[name]["items"].is_u64(), "{name}.items");
    }
    assert_eq!(categories["games"]["bytes"], 18);
    assert_eq!(categories["games"]["items"], 1);
    engine.shutdown().await;
}

#[tokio::test]
async fn an_action_forgets_the_cache() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    engine.storage_usage(false).await.unwrap();
    assert_eq!(walks(&engine), 1);

    engine.clear_media_cache().await.unwrap();
    engine.storage_usage(false).await.unwrap();

    assert_eq!(walks(&engine), 2);
    engine.shutdown().await;
}

#[tokio::test]
async fn storage_usage_after_shutdown_is_refused() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    engine.shutdown().await;

    let refused = engine.storage_usage(false).await.unwrap_err();

    assert_eq!(refused.code, "engine.shuttingDown");
    assert_eq!(
        engine.prune_snapshots().await.unwrap_err().code,
        "engine.shuttingDown"
    );
}

#[test]
fn a_walk_that_started_before_an_action_does_not_keep_its_result() {
    use crate::storage::StorageCache;
    use crate::storage_dto::{StorageCategories, StorageUsage};

    let usage = StorageUsage {
        measured_at: chrono::Utc::now(),
        categories: StorageCategories::default(),
    };
    let cache = StorageCache::default();

    // An action finishes while the walk runs: what it measured may predate the deletion.
    let started = cache.started();
    cache.forget();
    cache.keep(started, usage);
    assert_eq!(cache.cached(), None);

    // A walk that started after the action is kept, until the next action.
    let started = cache.started();
    cache.keep(started, usage);
    assert_eq!(cache.cached(), Some(usage));
    cache.forget();
    assert_eq!(cache.cached(), None);
}
