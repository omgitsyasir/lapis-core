//! `identity_settings` and `set_identity_settings`: a signed document that syncs, so a stale
//! device never overwrites a newer value.

use lapis_domain::{DeviceVisibility, OpKind};

use crate::user_identity::test_support::Dev;
use crate::user_identity::test_support::{exchange, pair};
use crate::{IdentitySettings, IdentitySettingsInput, ProfileInput, RelaySettings};

fn visibility(kind: DeviceVisibility) -> IdentitySettingsInput {
    IdentitySettingsInput {
        device_visibility: Some(kind),
        relay: None,
    }
}

fn relay(profile: bool, stats: bool) -> IdentitySettingsInput {
    IdentitySettingsInput {
        device_visibility: None,
        relay: Some(RelaySettings { profile, stats }),
    }
}

fn settings_ops(dev: &Dev) -> usize {
    let store = &dev.engine.shared().store;
    let all = store.identity_all_versions(OpKind::IdentitySettings);
    all.unwrap().len()
}

fn profile_ops(dev: &Dev) -> usize {
    let store = &dev.engine.shared().store;
    store.identity_all_versions(OpKind::Profile).unwrap().len()
}

fn named(name: &str) -> ProfileInput {
    ProfileInput {
        display_name: name.to_owned(),
        ..ProfileInput::default()
    }
}

#[tokio::test]
async fn the_defaults_are_type_and_relay_both() {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    let shown = dev.engine.identity_settings().await.unwrap();
    assert_eq!(shown, IdentitySettings::default());
    assert_eq!(shown.device_visibility, DeviceVisibility::Type);
    assert_eq!(
        shown.relay,
        RelaySettings {
            profile: true,
            stats: true
        }
    );
    // Reading wrote nothing, and neither does an input that changes nothing.
    assert_eq!(settings_ops(&dev), 0);
    dev.engine
        .set_identity_settings(IdentitySettingsInput::default())
        .await
        .unwrap();
    dev.engine
        .set_identity_settings(visibility(DeviceVisibility::Type))
        .await
        .unwrap();
    assert_eq!(settings_ops(&dev), 0);
}

#[tokio::test]
async fn a_change_is_read_back_on_a_second_device() {
    let (a, b) = pair().await;
    a.engine
        .set_identity_settings(visibility(DeviceVisibility::Name))
        .await
        .unwrap();
    exchange(&a.engine, &b.engine).await;
    let on_b = b.engine.identity_settings().await.unwrap();
    assert_eq!(on_b.device_visibility, DeviceVisibility::Name);
    // An unchanged input writes nothing.
    let held = settings_ops(&a);
    a.engine
        .set_identity_settings(visibility(DeviceVisibility::Name))
        .await
        .unwrap();
    assert_eq!(settings_ops(&a), held);
}

#[tokio::test]
async fn changing_relay_writes_a_profile_that_carries_it() {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    // No profile yet: the settings alone change.
    dev.engine
        .set_identity_settings(relay(false, true))
        .await
        .unwrap();
    assert_eq!(profile_ops(&dev), 0);
    dev.engine.set_profile(named("Ada")).await.unwrap();
    let shown = dev.engine.my_documents().await.unwrap().profile.unwrap();
    assert_eq!(
        shown.relay,
        RelaySettings {
            profile: false,
            stats: true
        }
    );

    let before = profile_ops(&dev);
    dev.engine
        .set_identity_settings(relay(false, false))
        .await
        .unwrap();
    assert_eq!(profile_ops(&dev), before + 1);
    let shown = dev.engine.my_documents().await.unwrap().profile.unwrap();
    assert_eq!(
        shown.relay,
        RelaySettings {
            profile: false,
            stats: false
        }
    );
    // A visibility change does not touch the profile.
    dev.engine
        .set_identity_settings(visibility(DeviceVisibility::Hidden))
        .await
        .unwrap();
    assert_eq!(profile_ops(&dev), before + 1);
}

#[tokio::test]
async fn a_stale_device_does_not_overwrite_the_relay_setting() {
    let (a, b) = pair().await;
    a.engine.set_profile(named("Ada")).await.unwrap();
    exchange(&a.engine, &b.engine).await;
    // B changes the setting; A has not seen it when it edits its profile, so the profile it
    // publishes still says relay true.
    b.engine
        .set_identity_settings(relay(false, false))
        .await
        .unwrap();
    let stale = a.engine.set_profile(named("Ada L")).await.unwrap();
    assert_eq!(
        stale.relay,
        RelaySettings {
            profile: true,
            stats: true
        }
    );
    exchange(&a.engine, &b.engine).await;
    // The settings are a document of their own, so the newer one stands, and the profile
    // follows it on every device.
    let off = RelaySettings {
        profile: false,
        stats: false,
    };
    for dev in [&a, &b] {
        let settings = dev.engine.identity_settings().await.unwrap();
        assert_eq!(settings.relay, off);
        let shown = dev.engine.my_documents().await.unwrap().profile.unwrap();
        assert_eq!(shown.display_name, "Ada L");
        assert_eq!(shown.relay, off);
    }
}
