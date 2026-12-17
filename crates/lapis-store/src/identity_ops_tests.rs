use lapis_domain::{Hlc, OpChange, OpKind};
use serde_json::json;

use crate::Store;
use crate::StoreError;
use crate::test_support::{all_ops, receive_unfiltered, remote_op};

const ALL: [OpKind; 5] = [
    OpKind::UserKey,
    OpKind::DeviceCertificate,
    OpKind::DeviceRevocation,
    OpKind::JoinRequest,
    OpKind::JoinGrant,
];

#[test]
fn write_identity_op_refuses_the_old_kinds() {
    let store = Store::open_in_memory().unwrap();
    for kind in [
        OpKind::Game,
        OpKind::Device,
        OpKind::HostSettings,
        OpKind::Playtime,
    ] {
        let refused = store.write_identity_op(kind, "x", OpChange::Set(json!({})));
        assert!(matches!(refused, Err(StoreError::Op(_))), "{kind:?}");
        assert!(store.identity_ops(kind).is_err());
    }
    assert!(all_ops(&store).is_empty());
}

#[test]
fn identity_ops_return_the_newest_op_per_entity_with_tombstones_as_none() {
    let store = Store::open_in_memory().unwrap();
    store
        .write_identity_op(OpKind::JoinRequest, "r1", OpChange::Set(json!({"n": 1})))
        .unwrap();
    store
        .write_identity_op(OpKind::JoinRequest, "r1", OpChange::Set(json!({"n": 2})))
        .unwrap();
    store
        .write_identity_op(OpKind::JoinRequest, "r2", OpChange::Set(json!({"n": 3})))
        .unwrap();
    store
        .write_identity_op(OpKind::JoinRequest, "r2", OpChange::Tombstone)
        .unwrap();
    store
        .write_identity_op(OpKind::JoinGrant, "r1", OpChange::Set(json!({"g": 1})))
        .unwrap();

    let rows = store.identity_ops(OpKind::JoinRequest).unwrap();

    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].entity, "r1");
    assert_eq!(rows[0].value, Some(json!({"n": 2})));
    assert_eq!(rows[1].entity, "r2");
    assert_eq!(rows[1].value, None);
    assert_eq!(store.identity_ops(OpKind::JoinGrant).unwrap().len(), 1);
    assert!(store.identity_ops(OpKind::UserKey).unwrap().is_empty());
}

#[test]
fn a_batch_is_written_together_and_the_newest_clock_is_reported() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(store.newest_identity_hlc().unwrap(), None);

    let ops = store
        .write_identity_ops(vec![
            (OpKind::UserKey, "u".into(), OpChange::Set(json!({"a": 1}))),
            (
                OpKind::DeviceCertificate,
                "u/d".into(),
                OpChange::Set(json!({})),
            ),
        ])
        .unwrap();

    assert_eq!(ops.len(), 2);
    assert_eq!(store.newest_identity_hlc().unwrap(), Some(ops[1].hlc));
    assert!(
        store
            .write_identity_ops(vec![
                (OpKind::UserKey, "v".into(), OpChange::Set(json!({}))),
                (OpKind::Game, "g".into(), OpChange::Set(json!({}))),
            ])
            .is_err()
    );
    assert_eq!(store.identity_ops(OpKind::UserKey).unwrap().len(), 1);
}

#[test]
fn received_identity_ops_are_applied_and_flagged() {
    let store = Store::open_in_memory().unwrap();
    let hlc = |wall| Hlc::new(wall, 0);

    let report = receive_unfiltered(
        &store,
        &[remote_op(
            "other",
            hlc(1000),
            "deviceCertificate",
            "u/other",
            "",
            OpChange::Set(json!({"x": 1})),
        )],
    );
    assert!(report.identity_changed);
    assert!(!report.join_mailbox_changed);
    assert_eq!(report.applied, 1);

    let report = receive_unfiltered(
        &store,
        &[
            remote_op(
                "other",
                hlc(1001),
                "joinRequest",
                "r",
                "",
                OpChange::Set(json!({})),
            ),
            remote_op(
                "other",
                hlc(1002),
                "joinGrant",
                "r",
                "",
                OpChange::Tombstone,
            ),
        ],
    );
    assert!(report.join_mailbox_changed);
    assert!(!report.identity_changed);
    assert_eq!(report.applied, 2);

    // Nothing is left to apply, and the state is read from the op log.
    assert!(!store.apply_pending().unwrap().identity_changed);
    let rows = store.identity_ops(OpKind::DeviceCertificate).unwrap();
    assert_eq!(rows[0].device_id, "other");
}

#[test]
fn an_identity_op_with_a_field_or_no_entity_is_invalid() {
    let store = Store::open_in_memory().unwrap();
    for kind in ALL {
        let report = receive_unfiltered(
            &store,
            &[remote_op(
                "other",
                Hlc::new(2000, 0),
                kind.as_str(),
                "e",
                "/x",
                OpChange::Set(json!({})),
            )],
        );
        assert_eq!(report.invalid.len(), 1, "{kind:?}");
        assert_eq!(report.applied, 0);
        assert!(!report.identity_changed && !report.join_mailbox_changed);
    }
    assert!(store.identity_ops(OpKind::UserKey).unwrap().is_empty());
}

#[test]
fn every_version_of_an_entity_is_returned_oldest_first() {
    let store = Store::open_in_memory().unwrap();
    for n in 1..=3 {
        let change = OpChange::Set(json!({"g": n}));
        store
            .write_identity_op(OpKind::JoinGrant, "r1", change)
            .unwrap();
    }
    store
        .write_identity_op(OpKind::JoinGrant, "r1", OpChange::Tombstone)
        .unwrap();
    store
        .write_identity_op(OpKind::JoinGrant, "r2", OpChange::Set(json!({"g": 9})))
        .unwrap();

    let versions = store.identity_op_versions(OpKind::JoinGrant, "r1").unwrap();
    let values: Vec<_> = versions.iter().map(|v| v.value.clone()).collect();
    assert_eq!(
        values,
        [
            Some(json!({"g": 1})),
            Some(json!({"g": 2})),
            Some(json!({"g": 3})),
            None
        ]
    );
    assert!(versions.windows(2).all(|w| w[0].hlc < w[1].hlc));
    assert!(
        store
            .identity_op_versions(OpKind::JoinGrant, "none")
            .unwrap()
            .is_empty()
    );
    assert!(store.identity_op_versions(OpKind::Game, "r1").is_err());
}
