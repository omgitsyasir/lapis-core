use lapis_domain::{OpKind, VersionVector};

use crate::test_support::until;
use crate::user_identity::test_support::{Dev, PASSPHRASE, exchange, pair};
use crate::{EngineEvent, IdentityState};

const IDENTITY_KINDS: [OpKind; 5] = [
    OpKind::UserKey,
    OpKind::DeviceCertificate,
    OpKind::DeviceRevocation,
    OpKind::JoinRequest,
    OpKind::JoinGrant,
];

/// How many identity ops the device holds.
fn identity_ops(dev: &Dev) -> usize {
    let store = &dev.engine.shared().store;
    IDENTITY_KINDS
        .iter()
        .map(|kind| store.identity_ops(*kind).unwrap().len())
        .sum()
}

async fn setting_keys(dev: &Dev) -> Vec<String> {
    dev.engine.shared().store.all_setting_keys().unwrap()
}

#[tokio::test]
async fn open_creates_nothing() {
    let dev = Dev::new().await;
    assert!(dev.entries().is_empty());
    assert_eq!(identity_ops(&dev), 0);
    assert!(
        !setting_keys(&dev)
            .await
            .iter()
            .any(|k| k.starts_with("identity."))
    );
    assert_eq!(dev.engine.identity().await.unwrap(), IdentityState::None);
    // Reading it touched nothing either.
    assert!(dev.entries().is_empty());
    assert_eq!(identity_ops(&dev), 0);

    for error in [
        dev.engine.revoke_device("some-device").await.unwrap_err(),
        dev.engine
            .export_recovery_kit(PASSPHRASE.into())
            .await
            .unwrap_err(),
    ] {
        assert_eq!(error.code, "identity.none");
    }
    assert_eq!(identity_ops(&dev), 0);
    assert!(
        !setting_keys(&dev)
            .await
            .iter()
            .any(|k| k.starts_with("identity."))
    );

    // A folder an earlier engine used, opened again.
    let Dev { bed, engine, .. } = dev;
    engine.shutdown().await;
    let (again, _) = bed.open().await;
    assert_eq!(again.identity().await.unwrap(), IdentityState::None);
    let batch = again
        .export_changes(VersionVector::new(), None)
        .await
        .unwrap();
    let identity_kinds: Vec<&str> = IDENTITY_KINDS.iter().map(|k| k.as_str()).collect();
    assert!(
        batch
            .ops
            .iter()
            .all(|op| !identity_kinds.contains(&op["kind"].as_str().unwrap_or_default()))
    );
}

#[tokio::test]
async fn create_identity_ready() {
    let dev = Dev::new().await;
    let mut events = dev.engine.subscribe();
    let state = dev.engine.create_identity().await.unwrap();
    let IdentityState::Ready {
        user_id,
        fingerprint,
        device_id,
        devices,
        ..
    } = &state
    else {
        panic!("not ready: {state:?}");
    };
    assert_eq!(user_id.as_str().len(), 52);
    assert_eq!(fingerprint, &user_id.as_str()[..4].to_ascii_uppercase());
    assert_eq!(device_id, &dev.id);
    assert_eq!(devices.len(), 1);
    assert!(devices[0].is_this_device && devices[0].device_id == dev.id);
    assert_eq!(dev.engine.identity().await.unwrap(), state);
    assert_eq!(dev.entries(), vec!["user-key".to_owned()]);

    let seen = until(&mut events, |e| matches!(e, EngineEvent::DevicesChanged)).await;
    assert!(seen.contains(&EngineEvent::IdentityChanged {
        state: crate::IdentityStateKind::Ready
    }));

    let again = dev.engine.create_identity().await.unwrap_err();
    assert_eq!(again.code, "identity.exists");
    assert_eq!(dev.engine.identity().await.unwrap(), state);
}

#[tokio::test]
async fn the_state_serializes_tagged_by_state() {
    let dev = Dev::new().await;
    let none = serde_json::to_value(dev.engine.identity().await.unwrap()).unwrap();
    assert_eq!(none, serde_json::json!({"state": "none"}));
    let ready = serde_json::to_value(dev.engine.create_identity().await.unwrap()).unwrap();
    assert_eq!(ready["state"], "ready");
    for member in ["userId", "fingerprint", "createdAt", "deviceId", "devices"] {
        assert!(ready.get(member).is_some(), "{member}");
    }
}

#[tokio::test]
async fn without_a_keychain_creating_fails_and_writes_nothing() {
    let dev = Dev::new().await;
    dev.secrets.set_unavailable(true);
    let error = dev.engine.create_identity().await.unwrap_err();
    assert_eq!(error.code, "identity.keychain");
    assert_eq!(identity_ops(&dev), 0);
    dev.secrets.set_unavailable(false);
    assert!(dev.entries().is_empty());
    assert_eq!(dev.engine.identity().await.unwrap(), IdentityState::None);
    // And it works once the keychain does.
    assert!(dev.engine.create_identity().await.is_ok());
}

#[tokio::test]
async fn a_keychain_that_goes_away_is_an_error_not_a_lost_identity() {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    dev.secrets.set_unavailable(true);
    assert_eq!(
        dev.engine.identity().await.unwrap_err().code,
        "identity.keychain"
    );
    dev.secrets.set_unavailable(false);
    assert!(matches!(
        dev.engine.identity().await.unwrap(),
        IdentityState::Ready { .. }
    ));
}

#[tokio::test]
async fn revoke_device() {
    let (a, b) = pair().await;
    let mut a_events = a.engine.subscribe();
    let mut b_events = b.engine.subscribe();
    let IdentityState::Ready { devices, .. } = a.engine.identity().await.unwrap() else {
        panic!("not ready");
    };
    assert_eq!(devices.len(), 2);

    a.engine.revoke_device(&b.id).await.unwrap();
    let seen = until(&mut a_events, |e| {
        matches!(e, EngineEvent::DeviceRevoked { .. })
    })
    .await;
    assert!(seen.contains(&EngineEvent::DeviceRevoked {
        device_id: b.id.clone()
    }));
    let IdentityState::Ready { devices, .. } = a.engine.identity().await.unwrap() else {
        panic!("not ready");
    };
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].device_id, a.id);

    // B learns of it by sync: it is out, and its key is gone.
    exchange(&a.engine, &b.engine).await;
    let seen = until(&mut b_events, |e| {
        matches!(e, EngineEvent::DeviceRevoked { .. })
    })
    .await;
    assert!(seen.contains(&EngineEvent::IdentityChanged {
        state: crate::IdentityStateKind::None
    }));
    assert!(seen.contains(&EngineEvent::DeviceRevoked {
        device_id: b.id.clone()
    }));
    assert_eq!(b.engine.identity().await.unwrap(), IdentityState::None);
    assert!(!b.has_key());
    for error in [
        b.engine
            .export_recovery_kit(PASSPHRASE.into())
            .await
            .unwrap_err(),
        b.engine.revoke_device(&a.id).await.unwrap_err(),
    ] {
        assert_eq!(error.code, "identity.revoked");
    }
    // A still lists only itself, and is unchanged by the exchange.
    let IdentityState::Ready { devices, .. } = a.engine.identity().await.unwrap() else {
        panic!("not ready");
    };
    assert_eq!(devices.len(), 1);
}

#[tokio::test]
async fn revoking_this_device_or_an_unknown_one() {
    let (a, _b) = pair().await;
    let this = a.engine.revoke_device(&a.id).await.unwrap_err();
    assert_eq!(this.code, "sync.thisDevice");
    let before = identity_ops(&a);
    let mut events = a.engine.subscribe();
    a.engine.revoke_device("no-such-device").await.unwrap();
    assert_eq!(identity_ops(&a), before);
    while let Ok(event) = events.try_recv() {
        assert!(
            !matches!(event, EngineEvent::DeviceRevoked { .. }),
            "{event:?}"
        );
    }
}

#[tokio::test]
async fn restoring_on_a_revoked_device_clears_the_marker_and_makes_it_ready_again() {
    let (a, b) = pair().await;
    a.engine.revoke_device(&b.id).await.unwrap();
    exchange(&a.engine, &b.engine).await;
    assert_eq!(b.engine.identity().await.unwrap(), IdentityState::None);

    let kit = a
        .engine
        .export_recovery_kit(PASSPHRASE.into())
        .await
        .unwrap();
    let state = b
        .engine
        .restore_identity(kit.text, PASSPHRASE.into())
        .await
        .unwrap();
    assert!(matches!(state, IdentityState::Ready { .. }));
    assert!(b.has_key());
    exchange(&a.engine, &b.engine).await;
    for dev in [&a, &b] {
        let IdentityState::Ready { devices, .. } = dev.engine.identity().await.unwrap() else {
            panic!("not ready");
        };
        assert_eq!(devices.len(), 2);
    }
}

#[tokio::test]
async fn a_second_device_in_the_group_announces_itself_to_the_first() {
    let a = Dev::new().await;
    a.engine.create_identity().await.unwrap();
    let mut events = a.engine.subscribe();
    let b = Dev::new().await;
    let kit = a
        .engine
        .export_recovery_kit(PASSPHRASE.into())
        .await
        .unwrap();
    b.engine
        .restore_identity(kit.text, PASSPHRASE.into())
        .await
        .unwrap();
    crate::user_identity::test_support::carry(&b.engine, &a.engine).await;
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::IdentityChanged { .. })
    })
    .await;
    assert!(seen.contains(&EngineEvent::DevicesChanged));
}
