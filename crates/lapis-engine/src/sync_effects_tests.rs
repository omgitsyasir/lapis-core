use std::collections::BTreeSet;

use lapis_domain::DiagnosticFilter;
use lapis_store::{DroppedValue, InvalidOp, MergeReport, ReceivedOps};
use uuid::Uuid;

use super::*;
use crate::test_support::{Bed, until};

fn game(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

#[tokio::test]
async fn a_merge_is_announced_and_what_was_refused_is_logged_once() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();
    let applied = Applied {
        received: Some(ReceivedOps {
            skewed: true,
            rejected: vec![(0, "malformed".to_owned())],
            ..Default::default()
        }),
        report: MergeReport {
            invalid: vec![InvalidOp {
                op_id: "d/1".to_owned(),
                reason: "no".to_owned(),
            }],
            dropped: vec![DroppedValue {
                game_id: game(1),
                field: "/title".to_owned(),
                reason: "unsafe".to_owned(),
            }],
            changed_games: BTreeSet::from([game(1)]),
            removed_games: BTreeSet::from([game(2)]),
            kept_deletes: vec![game(3)],
            devices_changed: true,
            ..Default::default()
        },
        new_pending: vec![(game(1), vec!["play".to_owned()])],
        ..Default::default()
    };
    let inner = engine.shared();
    after_merge(&inner, &applied, "hub").await;
    after_merge(&inner, &applied, "hub").await;

    let entries = engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    let count = |code: &str| entries.iter().filter(|e| e.code == code).count();
    assert_eq!(count("sync.invalidOp"), 2);
    assert_eq!(count("sync.deleteKept"), 2);
    assert_eq!(count("sync.unsafeValueDropped"), 2);
    assert_eq!(count("sync.actionsPending"), 2);
    // Once a day for each source.
    assert_eq!(count("sync.clockSkew"), 1);

    let seen = until(&mut events, |e| matches!(e, EngineEvent::DevicesChanged)).await;
    let removed = EngineEvent::GameStateChanged {
        game_id: game(2),
        state: None,
    };
    assert!(seen.contains(&removed));
    let kept = EngineEvent::GameChanged { game_id: game(3) };
    until(&mut events, |e| *e == kept).await;
    engine.shutdown().await;
}
