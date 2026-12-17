//! `set_profile` and the own profile as published (`docs/reference/engine/documents.md`).

use lapis_domain::{Hlc, OpKind, StoreIdRef};
use serde_json::json;

use super::own_profile::publish_profile;
use crate::user_identity::keys::verify_envelope;
use crate::user_identity::test_support::{Dev, TestClock};
use crate::user_identity::view::IdentityView;
use crate::{IdentitySettingsInput, ProfileInput, RelaySettings};

fn input(name: &str) -> ProfileInput {
    ProfileInput {
        display_name: name.to_owned(),
        ..ProfileInput::default()
    }
}

fn profile_ops(dev: &Dev) -> usize {
    let store = &dev.engine.shared().store;
    store.identity_all_versions(OpKind::Profile).unwrap().len()
}

#[tokio::test]
async fn every_call_is_identity_none_before_an_identity() {
    let dev = Dev::new().await;
    let calls = [
        dev.engine.set_profile(input("A")).await.err(),
        dev.engine.my_documents().await.err(),
        dev.engine.identity_settings().await.err(),
        dev.engine.clear_avatar().await.err(),
        dev.engine.rotate_user_key().await.err(),
        dev.engine.avatar(&"0".repeat(64)).await.err(),
        dev.engine.set_avatar(vec![1, 2, 3]).await.err(),
        dev.engine
            .set_identity_settings(IdentitySettingsInput::default())
            .await
            .err(),
    ];
    for error in calls {
        assert_eq!(error.unwrap().code, "identity.none");
    }
    assert_eq!(profile_ops(&dev), 0);
}

#[tokio::test]
async fn set_profile_publishes_a_verifying_version() {
    let clock = TestClock::new();
    let dev = Dev::with(|config| config.clock = clock.clone()).await;
    dev.engine.create_identity().await.unwrap();
    let before = clock.now_ms();
    let shown = dev
        .engine
        .set_profile(ProfileInput {
            display_name: "  Ada  ".into(),
            status_text: Some("hello".into()),
            accent: Some("#AABBCC".into()),
        })
        .await
        .unwrap();
    assert_eq!(shown.display_name, "Ada");
    assert_eq!(shown.accent.as_deref(), Some("#aabbcc"));
    assert_eq!(shown.issued_at_ms, before);
    assert!(shown.version.parse::<Hlc>().is_ok());

    let mine = dev.engine.my_documents().await.unwrap();
    assert_eq!(mine.profile.as_ref(), Some(&shown));
    let inner = dev.engine.shared();
    let view = IdentityView::load(&inner.store, &*dev.secrets)
        .unwrap()
        .unwrap();
    let rows = inner
        .store
        .identity_op_versions(OpKind::Profile, view.user_id.as_str())
        .unwrap();
    assert_eq!(rows.len(), 1);
    let envelope = serde_json::from_value(rows[0].value.clone().unwrap()).unwrap();
    assert!(verify_envelope(&envelope, &view.public_key).is_ok());
}

#[tokio::test]
async fn a_second_version_is_greater_and_keeps_the_rest() {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    let first = dev.engine.set_profile(input("A")).await.unwrap();
    dev.engine
        .set_identity_settings(IdentitySettingsInput {
            device_visibility: None,
            relay: Some(RelaySettings {
                profile: false,
                stats: true,
            }),
        })
        .await
        .unwrap();
    // What core-04 will do for a store id: the same edit through `publish_profile`.
    let inner = dev.engine.shared();
    let view = crate::user_identity::api::require_ready(&inner).unwrap();
    let store_id = StoreIdRef {
        namespace: "providera".into(),
        id: "42".into(),
    };
    let kept = store_id.clone();
    publish_profile(&inner, &view, move |p| p.store_ids.push(kept)).unwrap();

    let second = dev.engine.set_profile(input("B")).await.unwrap();
    assert!(second.version > first.version);
    assert_eq!(second.display_name, "B");
    assert_eq!(second.store_ids, vec![store_id]);
    assert_eq!(
        second.relay,
        RelaySettings {
            profile: false,
            stats: true
        }
    );
    // The status and accent are the call's own: absent clears them.
    assert_eq!(second.status_text, "");
    assert!(second.accent.is_none());
}

#[tokio::test]
async fn invalid_input_names_the_paths_and_writes_nothing() {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    dev.engine.set_profile(input("Ada")).await.unwrap();
    let held = profile_ops(&dev);
    let bad = [
        (input(&"x".repeat(65)), vec!["/displayName"]),
        (input("  "), vec!["/displayName"]),
        (input("bad\u{202E}name"), vec!["/displayName"]),
        (
            ProfileInput {
                display_name: "ok".into(),
                status_text: Some("s".repeat(141)),
                accent: Some("red".into()),
            },
            vec!["/statusText", "/accent"],
        ),
        (
            ProfileInput {
                display_name: "ok".into(),
                status_text: Some("tab\there".into()),
                accent: None,
            },
            vec!["/statusText"],
        ),
    ];
    for (given, paths) in bad {
        let error = dev.engine.set_profile(given).await.unwrap_err();
        assert_eq!(error.code, "document.invalid");
        assert_eq!(error.data.unwrap()["paths"], json!(paths));
    }
    assert_eq!(profile_ops(&dev), held);
    // The limits themselves pass: 64 bytes, 140 characters.
    let edge = ProfileInput {
        display_name: "n".repeat(64),
        status_text: Some("é".repeat(140)),
        accent: Some("#000000".into()),
    };
    assert!(dev.engine.set_profile(edge).await.is_ok());
}

#[tokio::test]
async fn a_newer_garbled_op_does_not_hide_the_profile() {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    let shown = dev.engine.set_profile(input("Ada")).await.unwrap();
    let inner = dev.engine.shared();
    let view = IdentityView::load(&inner.store, &*dev.secrets)
        .unwrap()
        .unwrap();
    inner
        .store
        .write_identity_op(
            OpKind::Profile,
            view.user_id.as_str(),
            lapis_domain::OpChange::Set(json!({"junk": 1})),
        )
        .unwrap();
    assert_eq!(
        dev.engine.my_documents().await.unwrap().profile,
        Some(shown)
    );
}
