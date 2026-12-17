//! A profile that says something else about the relay than the settings is published again,
//! once, and never in a way that would have to be repeated at every merge.

use lapis_domain::{
    ChangeBatch, Hlc, IdentitySettingsInput, KIND_IDENTITY_SETTINGS, KIND_PROFILE, OpChange,
    OpKind, ProfilePayload, RelaySettings, SyncOp, VersionVector,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::own_profile::{load_own, own_landed};
use crate::user_identity::api::require_ready;
use crate::user_identity::test_support::{Dev, exchange, pair};
use crate::{LapisEngine, ProfileInput};

fn relay_off() -> IdentitySettingsInput {
    IdentitySettingsInput {
        device_visibility: None,
        relay: Some(RelaySettings {
            profile: false,
            stats: false,
        }),
    }
}

fn named(name: &str) -> ProfileInput {
    ProfileInput {
        display_name: name.to_owned(),
        ..ProfileInput::default()
    }
}

fn ops(dev: &Dev, kind: OpKind) -> usize {
    let store = &dev.engine.shared().store;
    store.identity_all_versions(kind).unwrap().len()
}

fn land_again(dev: &Dev) {
    let inner = dev.engine.shared();
    let view = require_ready(&inner).unwrap();
    own_landed(&inner, &view).unwrap();
    own_landed(&inner, &view).unwrap();
}

/// A device with a profile and relaying switched off.
async fn settled() -> Dev {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    dev.engine.set_profile(named("Ada")).await.unwrap();
    dev.engine.set_identity_settings(relay_off()).await.unwrap();
    dev
}

/// The newest profile with relaying on, as a device that missed the change would write it.
fn stale_profile(dev: &Dev, wall: i64) -> (OpKind, Value) {
    let inner = dev.engine.shared();
    let view = require_ready(&inner).unwrap();
    let now = inner.documents.now_ms();
    let (mut payload, _): (ProfilePayload, _) =
        load_own(&inner.store, &view, now).unwrap().unwrap();
    payload.version = Hlc::new(u64::try_from(wall).unwrap(), 0).to_string();
    payload.issued_at_ms = wall;
    payload.relay = RelaySettings::default();
    let key = view.ready_key(&inner.device_id).unwrap();
    let envelope = key
        .sign_envelope(KIND_PROFILE, &payload.to_payload().unwrap())
        .unwrap();
    (OpKind::Profile, serde_json::to_value(envelope).unwrap())
}

/// Applies ops of another device, each with the clock `wall`.
async fn arrive(dev: &Dev, wall: i64, values: Vec<(OpKind, Value)>) {
    let user = require_ready(&dev.engine.shared()).unwrap().user_id;
    let wall = u64::try_from(wall).unwrap();
    let mut counter = 0;
    let ops = values
        .into_iter()
        .map(|(kind, value)| {
            counter += 1;
            let hlc = Hlc::new(wall, counter);
            let change = OpChange::Set(value);
            let op = SyncOp::local("other", hlc, kind, user.as_str(), "", change);
            serde_json::to_value(op).unwrap()
        })
        .collect();
    let last = Hlc::new(wall, counter).to_string();
    let batch = ChangeBatch {
        batch_id: Uuid::new_v4(),
        schema: lapis_domain::OP_SCHEMA,
        ops,
        next: VersionVector::from([("other".to_owned(), last)]),
        more: false,
    };
    dev.engine.apply_changes(batch).await.unwrap();
}

fn relay_of(dev: &Dev) -> RelaySettings {
    let inner = dev.engine.shared();
    let view = require_ready(&inner).unwrap();
    let now = inner.documents.now_ms();
    let found = load_own(&inner.store, &view, now).unwrap();
    found.unwrap().0.relay
}

#[tokio::test]
async fn a_stale_relay_is_repaired_once_and_a_second_pass_writes_nothing() {
    let dev = settled().await;
    let before = ops(&dev, OpKind::Profile);
    let now = chrono::Utc::now().timestamp_millis();
    arrive(&dev, now, vec![stale_profile(&dev, now)]).await;
    assert_eq!(ops(&dev, OpKind::Profile), before + 2);
    assert!(!relay_of(&dev).profile);
    land_again(&dev);
    assert_eq!(ops(&dev, OpKind::Profile), before + 2);
}

#[tokio::test]
async fn a_profile_that_a_new_op_could_not_supersede_is_not_rewritten_at_every_merge() {
    let dev = settled().await;
    let before = ops(&dev, OpKind::Profile);
    // A device whose clock is 8 minutes fast: this one's clock stops 5 minutes ahead.
    let ahead = chrono::Utc::now().timestamp_millis() + 8 * 60_000;
    arrive(&dev, ahead, vec![stale_profile(&dev, ahead)]).await;
    land_again(&dev);
    assert_eq!(ops(&dev, OpKind::Profile), before + 1);
}

#[tokio::test]
async fn settings_this_device_cannot_read_yet_are_not_overruled() {
    let dev = settled().await;
    let before = ops(&dev, OpKind::Profile);
    let now = chrono::Utc::now().timestamp_millis();
    let later = now + 60 * 60_000;
    let settings = json!({
        "version": Hlc::new(u64::try_from(later).unwrap(), 0).to_string(),
        "issuedAtMs": later,
        "deviceVisibility": "type",
        "relay": {"profile": true, "stats": true},
    });
    let envelope = {
        let inner = dev.engine.shared();
        let view = require_ready(&inner).unwrap();
        let key = view.ready_key(&inner.device_id).unwrap();
        let bytes = serde_json::to_vec(&settings).unwrap();
        key.sign_envelope(KIND_IDENTITY_SETTINGS, &bytes).unwrap()
    };
    let ahead = vec![
        (
            OpKind::IdentitySettings,
            serde_json::to_value(envelope).unwrap(),
        ),
        stale_profile(&dev, now),
    ];
    arrive(&dev, now, ahead).await;
    land_again(&dev);
    assert_eq!(ops(&dev, OpKind::Profile), before + 1);
}

#[tokio::test]
async fn a_newer_profile_this_build_cannot_read_is_not_written_over() {
    let dev = settled().await;
    let before = ops(&dev, OpKind::Profile);
    let now = chrono::Utc::now().timestamp_millis();
    let unreadable = {
        let inner = dev.engine.shared();
        let view = require_ready(&inner).unwrap();
        let key = view.ready_key(&inner.device_id).unwrap();
        // What a newer client might write: a member of another type.
        let payload = json!({
            "version": Hlc::new(u64::try_from(now).unwrap(), 9).to_string(),
            "issuedAtMs": now,
            "displayName": {"first": "Ada"},
        });
        let bytes = serde_json::to_vec(&payload).unwrap();
        key.sign_envelope(KIND_PROFILE, &bytes).unwrap()
    };
    let stale = stale_profile(&dev, now);
    let newer = (OpKind::Profile, serde_json::to_value(unreadable).unwrap());
    arrive(&dev, now, vec![stale, newer]).await;
    land_again(&dev);
    assert_eq!(ops(&dev, OpKind::Profile), before + 2);
}

async fn count(engine: &LapisEngine) -> usize {
    let store = &engine.shared().store;
    store.identity_all_versions(OpKind::Profile).unwrap().len()
}

#[tokio::test]
async fn two_devices_with_different_views_converge_and_then_write_nothing() {
    let (a, b) = pair().await;
    a.engine.set_profile(named("Ada")).await.unwrap();
    exchange(&a.engine, &b.engine).await;
    a.engine.set_identity_settings(relay_off()).await.unwrap();
    b.engine.set_profile(named("Bea")).await.unwrap();
    exchange(&a.engine, &b.engine).await;
    for dev in [&a, &b] {
        assert!(!relay_of(dev).profile && !relay_of(dev).stats);
    }
    let written = (count(&a.engine).await, count(&b.engine).await);
    exchange(&a.engine, &b.engine).await;
    land_again(&a);
    land_again(&b);
    assert_eq!((count(&a.engine).await, count(&b.engine).await), written);
}
