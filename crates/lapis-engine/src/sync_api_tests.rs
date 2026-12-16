use lapis_domain::{ChangeBatch, MAX_BATCH_BYTES, MAX_BATCH_OPS, VersionVector};
use serde_json::json;

use crate::LapisEngine;
use crate::test_support::{Bed, request};
use crate::test_sync::Pair;

/// A fresh engine that has never heard of the game, and a valid batch from another device.
async fn fresh_and_batch() -> (Pair, LapisEngine, ChangeBatch) {
    let pair = Pair::new(true).await;
    pair.a.snapshot_saves(request(Pair::GAME)).await.unwrap();
    let batch = pair
        .a
        .export_changes(VersionVector::new(), None)
        .await
        .unwrap();
    assert!(batch.ops.len() > 1);
    let (fresh, _) = Bed::new().open().await;
    (pair, fresh, batch)
}

/// Nothing of the other device reached the engine.
async fn assert_nothing_stored(fresh: &LapisEngine, foreign: &str) {
    let ops = fresh
        .export_changes(VersionVector::new(), None)
        .await
        .unwrap()
        .ops;
    assert!(
        ops.iter().all(|op| op["deviceId"] != foreign),
        "an op of the other device was stored"
    );
    assert!(fresh.games().await.unwrap().is_empty());
    assert!(
        fresh
            .save_nodes(Pair::GAME)
            .await
            .map_or(true, |nodes| nodes.is_empty())
    );
}

#[tokio::test]
async fn a_batch_with_one_malformed_op_is_refused_whole_and_stores_nothing() {
    let (pair, fresh, mut batch) = fresh_and_batch().await;
    batch.ops.push(json!({"opId": "x"}));
    let refused = fresh.apply_changes(batch).await.unwrap_err();
    assert_eq!(refused.code, "sync.invalidBatch");
    assert_nothing_stored(&fresh, &pair.a_id).await;
    fresh.shutdown().await;
    pair.shutdown().await;
}

#[tokio::test]
async fn a_batch_over_the_op_count_is_refused_whole_and_stores_nothing() {
    let (pair, fresh, mut batch) = fresh_and_batch().await;
    let first = batch.ops[0].clone();
    batch.ops.resize(MAX_BATCH_OPS + 1, first);
    let refused = fresh.apply_changes(batch).await.unwrap_err();
    assert_eq!(refused.code, "sync.invalidBatch");
    assert_nothing_stored(&fresh, &pair.a_id).await;
    fresh.shutdown().await;
    pair.shutdown().await;
}

#[tokio::test]
async fn a_batch_over_the_byte_limit_is_refused_whole_and_stores_nothing() {
    let (pair, fresh, mut batch) = fresh_and_batch().await;
    let mut big = batch.ops[0].clone();
    big["pad"] = json!("x".repeat(MAX_BATCH_BYTES / 2 + 1));
    batch.ops.push(big.clone());
    batch.ops.push(big);
    let refused = fresh.apply_changes(batch).await.unwrap_err();
    assert_eq!(refused.code, "sync.invalidBatch");
    assert_nothing_stored(&fresh, &pair.a_id).await;
    fresh.shutdown().await;
    pair.shutdown().await;
}
