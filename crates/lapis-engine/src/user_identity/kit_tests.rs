use lapis_domain::{KIT_LEN, KitHeader, MAX_KIT_BYTES};
use serde_json::Value;

use super::codes::IdentityError;
use super::kit::{open_kit, seal_kit};
use crate::user_identity::test_support::{Dev, PASSPHRASE, hex, unhex};
use lapis_domain::KdfParams;

const FIXTURE: &str = include_str!("../../../../protocol/v1/fixtures/identity/kit-v1.json");

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn bytes_of<const N: usize>(fixture: &Value, key: &str) -> [u8; N] {
    unhex(fixture[key].as_str().unwrap()).try_into().unwrap()
}

#[test]
fn the_published_kit_decrypts_to_the_fixture_key() {
    let fixture = fixture();
    let kit = unhex(fixture["bytesHex"].as_str().unwrap());
    let passphrase = fixture["passphrase"].as_str().unwrap();
    let (secret, created) = open_kit(&kit, passphrase).unwrap();
    assert_eq!(hex(&*secret), fixture["secretKeyHex"].as_str().unwrap());
    assert_eq!(created, fixture["createdAtMs"].as_i64().unwrap());
}

#[test]
fn sealing_with_the_fixture_inputs_gives_the_fixture_bytes() {
    let fixture = fixture();
    let params = KdfParams {
        m_kib: 8,
        t: 1,
        p: 1,
    };
    let made = seal_kit(
        &bytes_of(&fixture, "secretKeyHex"),
        fixture["createdAtMs"].as_i64().unwrap(),
        fixture["passphrase"].as_str().unwrap(),
        params,
        bytes_of(&fixture, "saltHex"),
        bytes_of(&fixture, "nonceHex"),
    )
    .unwrap();
    assert_eq!(hex(&made), fixture["bytesHex"].as_str().unwrap());
    assert!(made.len() <= MAX_KIT_BYTES);
}

#[test]
fn a_wrong_passphrase_and_a_damaged_kit_are_the_same_failure() {
    let fixture = fixture();
    let kit = unhex(fixture["bytesHex"].as_str().unwrap());
    let right = fixture["passphrase"].as_str().unwrap();
    assert!(matches!(
        open_kit(&kit, "another passphrase"),
        Err(IdentityError::BadKit)
    ));
    for at in [0, 13, 20, 40, 60, kit.len() - 1] {
        let mut damaged = kit.clone();
        damaged[at] ^= 1;
        assert!(
            matches!(open_kit(&damaged, right), Err(IdentityError::BadKit)),
            "byte {at}"
        );
    }
    assert!(matches!(
        open_kit(&kit[..KIT_LEN - 1], right),
        Err(IdentityError::BadKit)
    ));
}

#[test]
fn a_hostile_header_is_refused_before_any_key_derivation() {
    let fixture = fixture();
    let mut kit = unhex(fixture["bytesHex"].as_str().unwrap());
    // m_cost = u32::MAX KiB would need 4 TiB if it ran.
    kit[13..17].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(KitHeader::parse(&kit).is_err());
    let started = std::time::Instant::now();
    assert!(matches!(
        open_kit(&kit, "anything at all"),
        Err(IdentityError::BadKit)
    ));
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
}

#[tokio::test]
async fn export_then_restore_on_a_fresh_engine_gives_the_same_user() {
    let a = Dev::new().await;
    let made = a.engine.create_identity().await.unwrap();
    let kit = a
        .engine
        .export_recovery_kit(PASSPHRASE.into())
        .await
        .unwrap();
    assert_eq!(kit.bytes.len(), KIT_LEN);
    assert_eq!(kit.text.replace('-', "").len(), 188);

    // Both forms restore: the text and the base64url bytes.
    let b = Dev::new().await;
    let restored = b
        .engine
        .restore_identity(kit.text.clone(), PASSPHRASE.into())
        .await
        .unwrap();
    let c = Dev::new().await;
    let again = c
        .engine
        .restore_identity(
            lapis_domain::base64url_encode(&kit.bytes),
            PASSPHRASE.into(),
        )
        .await
        .unwrap();
    let (
        crate::IdentityState::Ready {
            user_id: first,
            created_at: at,
            ..
        },
        crate::IdentityState::Ready {
            user_id: second,
            device_id,
            created_at: later,
            ..
        },
        crate::IdentityState::Ready { user_id: third, .. },
    ) = (made, restored, again)
    else {
        panic!("not ready");
    };
    assert_eq!((&first, &first), (&second, &third));
    assert_eq!(at, later);
    assert_eq!(device_id, b.id);
    assert!(b.has_key());
}

#[tokio::test]
async fn a_wrong_passphrase_a_damaged_kit_and_a_second_restore_fail() {
    let a = Dev::new().await;
    a.engine.create_identity().await.unwrap();
    let kit = a
        .engine
        .export_recovery_kit(PASSPHRASE.into())
        .await
        .unwrap();
    let b = Dev::new().await;

    let wrong = b
        .engine
        .restore_identity(kit.text.clone(), "another passphrase".into())
        .await;
    assert_eq!(wrong.unwrap_err().code, "identity.badKit");
    let damaged = kit.text.replacen('A', "B", 1);
    let broken = b.engine.restore_identity(damaged, PASSPHRASE.into()).await;
    assert_eq!(broken.unwrap_err().code, "identity.badKit");
    let nonsense = b
        .engine
        .restore_identity("hello".into(), PASSPHRASE.into())
        .await;
    assert_eq!(nonsense.unwrap_err().code, "identity.badKit");
    assert!(!b.has_key());
    assert!(b.engine.identity().await.unwrap() == crate::IdentityState::None);

    // Already ready: no second identity.
    let again = a.engine.restore_identity(kit.text, PASSPHRASE.into()).await;
    assert_eq!(again.unwrap_err().code, "identity.exists");
}

#[tokio::test]
async fn a_passphrase_of_11_characters_is_weak_and_12_is_enough() {
    let a = Dev::new().await;
    a.engine.create_identity().await.unwrap();
    let weak = a.engine.export_recovery_kit("elevenchars".into()).await;
    assert_eq!(weak.unwrap_err().code, "identity.weakPassphrase");
    // Characters, not bytes: twelve of them are enough though each takes two.
    let twelve = "ééééééééééée";
    assert_eq!(twelve.chars().count(), 12);
    assert!(a.engine.export_recovery_kit(twelve.into()).await.is_ok());
    assert!(
        a.engine
            .export_recovery_kit("twelve chars".into())
            .await
            .is_ok()
    );
}
