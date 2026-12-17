//! Own devices whose clocks disagree by more than a document may be ahead, editing and
//! exchanging over and over: the identity ops stop growing.

use std::sync::Arc;

use lapis_domain::{Dataset, DeviceVisibility, IdentitySettingsInput, RelaySettings};

use super::own_profile::own_landed;
use crate::ProfileInput;
use crate::user_identity::api::require_ready;
use crate::user_identity::test_support::{Dev, PASSPHRASE, TestClock, exchange};

fn named(name: &str) -> ProfileInput {
    ProfileInput {
        display_name: name.to_owned(),
        ..ProfileInput::default()
    }
}

fn settings(visibility: Option<DeviceVisibility>, relay: Option<bool>) -> IdentitySettingsInput {
    IdentitySettingsInput {
        device_visibility: visibility,
        relay: relay.map(|on| RelaySettings {
            profile: on,
            stats: on,
        }),
    }
}

/// Another device of `of`'s user, on a clock `ahead_ms` ahead.
async fn joined(of: &Dev, ahead_ms: i64) -> Dev {
    let clock = TestClock::new();
    clock.advance_ms(ahead_ms);
    let dev = Dev::with(|config| config.clock = Arc::clone(&clock) as _).await;
    let kit = of
        .engine
        .export_recovery_kit(PASSPHRASE.into())
        .await
        .unwrap();
    dev.engine
        .restore_identity(kit.text, PASSPHRASE.into())
        .await
        .unwrap();
    exchange(&of.engine, &dev.engine).await;
    dev
}

fn ops(devices: &[&Dev]) -> Vec<usize> {
    devices
        .iter()
        .map(|dev| {
            let store = &dev.engine.shared().store;
            let kinds = Dataset::Identity.kinds();
            let count = |kind: &lapis_domain::OpKind| store.identity_all_versions(*kind).unwrap();
            kinds.iter().map(|kind| count(kind).len()).sum()
        })
        .collect()
}

/// Every pair exchanges, and each device looks at what landed as after any merge.
async fn round(devices: &[&Dev]) {
    for (i, a) in devices.iter().enumerate() {
        for b in &devices[i + 1..] {
            exchange(&a.engine, &b.engine).await;
        }
    }
    for dev in devices {
        let inner = dev.engine.shared();
        let view = require_ready(&inner).unwrap();
        own_landed(&inner, &view).unwrap();
    }
}

async fn assert_settles(devices: &[&Dev]) {
    for _ in 0..3 {
        round(devices).await;
    }
    let held = ops(devices);
    for _ in 0..5 {
        round(devices).await;
        assert_eq!(ops(devices), held);
    }
}

/// Edits on both sides that disagree about the profile and the relay, then exchanges.
async fn edit_and_settle(a: &Dev, fast: &Dev, all: &[&Dev]) {
    a.engine.set_profile(named("Ada")).await.unwrap();
    round(all).await;
    let off = settings(None, Some(false));
    fast.engine.set_identity_settings(off).await.unwrap();
    fast.engine.set_profile(named("Bea")).await.unwrap();
    a.engine.set_profile(named("Anne")).await.unwrap();
    assert_settles(all).await;
    let shown = settings(Some(DeviceVisibility::Name), Some(true));
    a.engine.set_identity_settings(shown).await.unwrap();
    fast.engine.set_profile(named("Bee")).await.unwrap();
    assert_settles(all).await;
}

#[tokio::test]
async fn two_devices_twelve_minutes_apart_stop_writing() {
    let a = Dev::new().await;
    a.engine.create_identity().await.unwrap();
    let fast = joined(&a, 12 * 60_000).await;
    edit_and_settle(&a, &fast, &[&a, &fast]).await;
}

#[tokio::test]
async fn three_devices_with_one_twelve_minutes_fast_stop_writing() {
    let a = Dev::new().await;
    a.engine.create_identity().await.unwrap();
    let fast = joined(&a, 12 * 60_000).await;
    let third = joined(&a, 0).await;
    edit_and_settle(&a, &fast, &[&a, &fast, &third]).await;
}
