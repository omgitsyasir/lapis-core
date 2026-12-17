//! `set_avatar`, `clear_avatar` and `avatar`, and the own avatar reaching another device.

use lapis_domain::{AvatarFormat, OpKind, VersionVector};
use lapis_fs::BlobStore;
use serde_json::json;

use super::fixtures_build::read;
use crate::test_support::until;
use crate::user_identity::test_support::{Dev, pair, unhex};
use crate::{EngineEvent, IdentityStateKind, ProfileInput};

fn fixture(file: &str, name: &str) -> Vec<u8> {
    unhex(read(file)[name]["hex"].as_str().unwrap())
}

fn png() -> Vec<u8> {
    fixture("avatar-png", "png")
}

fn input(name: &str) -> ProfileInput {
    ProfileInput {
        display_name: name.to_owned(),
        ..ProfileInput::default()
    }
}

async fn with_profile() -> Dev {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    dev.engine.set_profile(input("Ada")).await.unwrap();
    dev
}

fn profile_ops(dev: &Dev) -> usize {
    let store = &dev.engine.shared().store;
    store.identity_all_versions(OpKind::Profile).unwrap().len()
}

#[tokio::test]
async fn the_png_and_the_webp_fixtures_are_set_and_read_back() {
    let dev = with_profile().await;
    let files = [
        ("avatar-png", "png", AvatarFormat::Png),
        ("avatar-webp", "vp8", AvatarFormat::Webp),
        ("avatar-webp", "vp8l", AvatarFormat::Webp),
        ("avatar-webp", "vp8x", AvatarFormat::Webp),
    ];
    for (file, name, format) in files {
        let bytes = fixture(file, name);
        let dto = dev.engine.set_avatar(bytes.clone()).await.unwrap();
        let expected = read(file)[name].clone();
        assert_eq!(dto.format, format);
        assert_eq!(dto.hash, expected["hash"].as_str().unwrap());
        assert_eq!(u64::from(dto.size), expected["size"].as_u64().unwrap());
        assert_eq!(u64::from(dto.width), expected["width"].as_u64().unwrap());
        assert_eq!(u64::from(dto.height), expected["height"].as_u64().unwrap());
        let profile = dev.engine.my_documents().await.unwrap().profile.unwrap();
        let named = profile.avatar.unwrap();
        assert_eq!(
            (named.hash, named.format, named.size),
            (dto.hash.clone(), format, dto.size)
        );
        assert_eq!(dev.engine.avatar(&dto.hash).await.unwrap(), bytes);
    }
}

#[tokio::test]
async fn no_bytes_appear_in_the_profile_payload() {
    let dev = with_profile().await;
    let dto = dev.engine.set_avatar(png()).await.unwrap();
    let inner = dev.engine.shared();
    let rows = inner.store.identity_all_versions(OpKind::Profile).unwrap();
    let envelope: lapis_domain::SignedEnvelope =
        serde_json::from_value(rows.last().unwrap().value.clone().unwrap()).unwrap();
    let payload = String::from_utf8(envelope.payload_bytes().unwrap()).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(
        parsed["avatar"],
        json!({"hash": dto.hash, "format": "png", "size": dto.size})
    );
    assert!(payload.len() < 600, "{payload}");
}

#[tokio::test]
async fn a_bad_image_is_avatar_invalid_and_writes_nothing() {
    let dev = with_profile().await;
    let held = profile_ops(&dev);
    let mut wide = png();
    // The width of the header's IHDR: 513.
    wide[16..20].copy_from_slice(&513u32.to_be_bytes());
    let truncated = png()[..20].to_vec();
    let cases = [
        (wide, "dimensions"),
        (vec![0u8; 64], "badMagic"),
        (truncated, "truncated"),
        (vec![0x89; 256 * 1024 + 1], "tooLarge"),
    ];
    for (bytes, reason) in cases {
        let error = dev.engine.set_avatar(bytes).await.unwrap_err();
        assert_eq!(error.code, "avatar.invalid");
        assert_eq!(error.data.unwrap()["reason"], reason);
    }
    assert_eq!(profile_ops(&dev), held);
}

#[tokio::test]
async fn without_a_profile_an_avatar_has_no_name_to_belong_to() {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    let error = dev.engine.set_avatar(png()).await.unwrap_err();
    assert_eq!(error.code, "document.invalid");
    assert_eq!(error.data.unwrap()["paths"], json!(["/displayName"]));
    assert_eq!(profile_ops(&dev), 0);
}

#[tokio::test]
async fn only_known_avatars_are_served() {
    let dev = with_profile().await;
    let dto = dev.engine.set_avatar(png()).await.unwrap();
    // A blob that is not an avatar: it sits in the same store.
    let inner = dev.engine.shared();
    let (other, _) = BlobStore::in_data_dir(&inner.data_dir)
        .put_bytes(b"a save file")
        .unwrap();
    for hash in [other, "f".repeat(64), "not a hash".to_owned()] {
        let error = dev.engine.avatar(&hash).await.unwrap_err();
        assert_eq!(error.code, "avatar.unknown", "{hash}");
    }
    assert!(dev.engine.avatar(&dto.hash).await.is_ok());
}

#[tokio::test]
async fn clearing_removes_the_member_in_the_next_version() {
    let dev = with_profile().await;
    dev.engine.set_avatar(png()).await.unwrap();
    let with = dev.engine.my_documents().await.unwrap().profile.unwrap();
    dev.engine.clear_avatar().await.unwrap();
    let without = dev.engine.my_documents().await.unwrap().profile.unwrap();
    assert!(without.avatar.is_none());
    assert!(without.version > with.version);
    // Nothing to clear writes nothing.
    let held = profile_ops(&dev);
    dev.engine.clear_avatar().await.unwrap();
    assert_eq!(profile_ops(&dev), held);
}

#[tokio::test]
async fn avatar_syncs_to_own_devices() {
    let (a, b) = pair().await;
    let mut events = b.engine.subscribe();
    a.engine.set_profile(input("Ada")).await.unwrap();
    let dto = a.engine.set_avatar(png()).await.unwrap();
    // The ops travel as in a sync pass.
    let batch = a
        .engine
        .export_changes(VersionVector::new(), None)
        .await
        .unwrap();
    b.engine.apply_changes(batch).await.unwrap();

    let seen = until(&mut events, |e| {
        *e == EngineEvent::IdentityChanged {
            state: IdentityStateKind::Ready,
        }
    })
    .await;
    assert!(!seen.is_empty(), "the profile landing was not announced");
    let profile = b.engine.my_documents().await.unwrap().profile.unwrap();
    assert_eq!(profile.display_name, "Ada");
    // The bytes are a blob, which has not arrived.
    assert_eq!(
        b.engine.avatar(&dto.hash).await.unwrap_err().code,
        "avatar.unknown"
    );

    // The blob arrives as the sync pass puts it in the store, and the hook runs.
    let inner = b.engine.shared();
    BlobStore::in_data_dir(&inner.data_dir)
        .put_bytes(&png())
        .unwrap();
    super::avatar_arrived(&inner).await;
    until(&mut events, |e| {
        *e == EngineEvent::IdentityChanged {
            state: IdentityStateKind::Ready,
        }
    })
    .await;
    assert_eq!(b.engine.avatar(&dto.hash).await.unwrap(), png());
    // Once is enough.
    super::avatar_arrived(&inner).await;
    while let Ok(event) = events.try_recv() {
        assert!(
            !matches!(event, EngineEvent::IdentityChanged { .. }),
            "{event:?}"
        );
    }
}
