//! Signed kinds are never deleted, locally or by merge.

use lapis_domain::{Hlc, OpChange, OpKind};
use serde_json::json;

use super::tests::{class, invalid, op};
use super::*;
use crate::Store;
use crate::test_support::receive_unfiltered;
use crate::test_support::remote_op;

#[test]
fn every_signed_kind_refuses_tombstones() {
    let signed: Vec<OpKind> = OpKind::ALL.into_iter().filter(|k| k.is_signed()).collect();
    assert_eq!(
        signed,
        vec![
            OpKind::UserKey,
            OpKind::DeviceCertificate,
            OpKind::DeviceRevocation,
            OpKind::Profile,
            OpKind::IdentitySettings,
            OpKind::KeyRotation,
            OpKind::FriendToken,
            OpKind::Invite,
            OpKind::RevokedTokens
        ]
    );
    for kind in signed {
        let mut tombstone = op("b", kind.as_str(), "e", "", json!(1));
        tombstone.value = None;
        tombstone.tombstone = Some(true);
        assert!(invalid(classify(&tombstone)), "{}", kind.as_str());
        // The same op as a set is fine.
        assert_eq!(
            class("b", kind.as_str(), "e", "", json!(1)),
            Class::Apply(kind)
        );
        // And a local write of a tombstone is refused.
        let store = Store::open_in_memory().unwrap();
        assert!(
            store
                .write_identity_op(kind, "e", OpChange::Tombstone)
                .is_err()
        );
    }
    // The mailbox kinds are tombstoned when a request ends.
    let mut gone = op("b", "joinGrant", "e", "", json!(1));
    gone.value = None;
    gone.tombstone = Some(true);
    assert_eq!(classify(&gone), Class::Apply(OpKind::JoinGrant));
}

#[test]
fn a_tombstone_for_a_revocation_is_refused_by_merge() {
    let store = Store::open_in_memory().unwrap();
    let good = remote_op(
        "b",
        Hlc::new(5, 0),
        "deviceRevocation",
        "rev/1",
        "",
        OpChange::Set(json!({"sig": "x"})),
    );
    let later = remote_op(
        "b",
        Hlc::new(9, 0),
        "deviceRevocation",
        "rev/1",
        "",
        OpChange::Tombstone,
    );
    let report = receive_unfiltered(&store, &[good, later]);
    assert_eq!((report.applied, report.invalid.len()), (1, 1));
    let rows = store.identity_ops(OpKind::DeviceRevocation).unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].value.is_some());
}
