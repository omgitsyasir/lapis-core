//! The guard of the signed kinds: every kind in `OpKind::SIGNED_KINDS` is read as the newest
//! version that verifies. The `match` over `OpKind` has no wildcard, so a kind added without
//! being classified here does not compile.

use lapis_domain::{OpChange, OpKind};

use super::signed_kinds_cases_tests::{case_for, write};
use crate::user_identity::keys::load_user_key;
use crate::user_identity::test_support::Dev;

/// Whether the engine reads the kind as a signed one. No wildcard: a new kind must be placed.
fn is_read_as_signed(kind: OpKind) -> bool {
    match kind {
        OpKind::UserKey
        | OpKind::DeviceCertificate
        | OpKind::DeviceRevocation
        | OpKind::Profile
        | OpKind::IdentitySettings
        | OpKind::KeyRotation
        | OpKind::FriendToken
        | OpKind::Invite
        | OpKind::RevokedTokens => true,
        OpKind::Game
        | OpKind::Alias
        | OpKind::Playtime
        | OpKind::AchievementDefinitions
        | OpKind::Achievement
        | OpKind::Session
        | OpKind::ConfigProfile
        | OpKind::SaveNode
        | OpKind::SaveLabel
        | OpKind::SaveHead
        | OpKind::Device
        | OpKind::GameExtensionSettings
        | OpKind::ExtensionConfig
        | OpKind::HostSettings
        | OpKind::JoinRequest
        | OpKind::JoinGrant
        | OpKind::Friend => false,
    }
}

#[test]
fn the_classification_matches_the_store_s_list() {
    for kind in OpKind::ALL {
        assert_eq!(
            is_read_as_signed(kind),
            OpKind::SIGNED_KINDS.contains(&kind),
            "{}",
            kind.as_str()
        );
    }
    assert_eq!(OpKind::SIGNED_KINDS.len(), 9);
}

#[tokio::test]
async fn every_signed_kind_reads_the_newest_that_verifies() {
    // Nothing reads a rotation while rotation is deferred.
    let read = OpKind::SIGNED_KINDS.into_iter();
    for kind in read.filter(|kind| *kind != OpKind::KeyRotation) {
        let dev = Dev::new().await;
        dev.engine.create_identity().await.unwrap();
        let key = load_user_key(&*dev.engine.shared().identity.secrets)
            .unwrap()
            .unwrap();
        let case = case_for(kind, &dev, &key).await;
        let name = kind.as_str();
        assert_eq!((case.read)(&dev), case.expected, "{name}: the real op");
        for (n, garbled) in case.garbled.iter().enumerate() {
            write(&dev, kind, &case.entity, garbled.clone());
            assert_eq!((case.read)(&dev), case.expected, "{name}: garbled op {n}");
        }
        if let Some((entity, value)) = &case.elsewhere {
            write(&dev, kind, entity, value.clone());
            assert_eq!((case.read)(&dev), case.expected, "{name}: wrong entity");
        }
        // A tombstone is refused at the store, so it never reaches a reader.
        let store = &dev.engine.shared().store;
        let refused = store.write_identity_op(kind, &case.entity, OpChange::Tombstone);
        assert!(refused.is_err(), "{name}: a tombstone was accepted");
        assert_eq!(
            (case.read)(&dev),
            case.expected,
            "{name}: after the tombstone"
        );
    }
}
