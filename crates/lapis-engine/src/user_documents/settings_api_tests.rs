//! `identity_settings` and `set_identity_settings`: a signed document of this install.

use lapis_domain::{DeviceVisibility, OpKind};

use crate::user_identity::test_support::Dev;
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
