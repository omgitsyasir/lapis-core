//! The cases of the guard test: for each signed kind, a real op, the garbled ones that
//! come after it and what the reader says.

use lapis_domain::{
    KIND_DEVICE_CERTIFICATE, KIND_DEVICE_REVOCATION, KIND_IDENTITY_SETTINGS, KIND_KEY_ROTATION,
    KIND_KEY_ROTATION_ACCEPT, KIND_PROFILE, KeyRotationPayload, OpChange, OpKind, RotationAccept,
    SignedEnvelope, UserKeyRecord, base64url_encode, certificate_entity, revocation_entity,
};
use serde_json::{Value, json};

use super::own_profile::{load_own, load_settings_doc};
use crate::user_identity::keys::UserKey;
use crate::user_identity::test_support::Dev;
use crate::user_identity::view::IdentityView;
use crate::{IdentitySettingsInput, ProfileInput};

/// How one signed kind is read, and what the real op reads as.
pub(super) struct Case {
    pub(super) entity: String,
    /// What the reader says with only the real op in the log.
    pub(super) expected: String,
    pub(super) read: fn(&Dev) -> String,
    /// Newer ops that must not change what the reader says, at `entity`.
    pub(super) garbled: Vec<Value>,
    /// An op that verifies but names another entity, written at that entity.
    pub(super) elsewhere: Option<(String, Value)>,
}

pub(super) fn view(dev: &Dev) -> IdentityView {
    let inner = dev.engine.shared();
    IdentityView::load(&inner.store, &*dev.secrets)
        .unwrap()
        .unwrap()
}

fn envelope_of(dev: &Dev, kind: OpKind, entity: &str) -> SignedEnvelope {
    let rows = dev
        .engine
        .shared()
        .store
        .identity_op_versions(kind, entity)
        .unwrap();
    let value = rows.last().unwrap().value.clone().unwrap();
    serde_json::from_value(value).unwrap()
}

/// The envelope with its payload replaced and its signature left as it was.
fn tampered(envelope: &SignedEnvelope) -> Value {
    let mut other = envelope.clone();
    other.payload = base64url_encode(br#"{"tampered":true}"#);
    serde_json::to_value(other).unwrap()
}

fn signed_by_another(kind: &str, payload: &[u8]) -> Value {
    let stranger = UserKey::generate().unwrap();
    serde_json::to_value(stranger.sign_envelope(kind, payload).unwrap()).unwrap()
}

pub(super) fn write(dev: &Dev, kind: OpKind, entity: &str, value: Value) {
    let store = &dev.engine.shared().store;
    store
        .write_identity_op(kind, entity, OpChange::Set(value))
        .unwrap();
}

fn payload_of(envelope: &SignedEnvelope) -> Vec<u8> {
    envelope.payload_bytes().unwrap()
}

async fn user_key_case(key: &UserKey) -> Case {
    let id = key.user_id();
    let mut wrong_key = key.record(1);
    wrong_key.public_key = base64url_encode(&UserKey::generate().unwrap().public());
    let other = UserKey::generate().unwrap();
    let foreign: UserKeyRecord = other.record(2);
    Case {
        entity: id.to_string(),
        expected: id.to_string(),
        read: |dev| view(dev).user_id.to_string(),
        garbled: vec![
            json!({"junk": 1}),
            serde_json::to_value(wrong_key).unwrap(),
            serde_json::to_value(foreign.clone()).unwrap(),
        ],
        elsewhere: Some((
            "someone-else".to_owned(),
            serde_json::to_value(foreign).unwrap(),
        )),
    }
}

async fn certificate_case(dev: &Dev, key: &UserKey) -> Case {
    let entity = certificate_entity(&key.user_id(), "dev-b");
    let real = key
        .certify("dev-b", Vec::new(), "00000000000000a1", 10)
        .unwrap();
    write(
        dev,
        OpKind::DeviceCertificate,
        &entity,
        serde_json::to_value(&real).unwrap(),
    );
    let other = key
        .certify("dev-c", Vec::new(), "00000000000000b2", 11)
        .unwrap();
    let payload = payload_of(&real);
    Case {
        entity,
        expected: "00000000000000a1".to_owned(),
        read: |dev| {
            let live = view(dev);
            let held = live
                .live_certificate("dev-b")
                .map(|c| c.certificate.serial.clone());
            held.unwrap_or_default()
        },
        garbled: vec![
            json!({"junk": 1}),
            tampered(&real),
            signed_by_another(KIND_DEVICE_CERTIFICATE, &payload),
        ],
        elsewhere: Some((
            certificate_entity(&key.user_id(), "dev-b"),
            serde_json::to_value(&other).unwrap(),
        )),
    }
}

async fn revocation_case(dev: &Dev, key: &UserKey) -> Case {
    let entity = revocation_entity(&key.user_id(), "00000000000000a1");
    let real = key.revoke("dev-b", "00000000000000a1", 10).unwrap();
    write(
        dev,
        OpKind::DeviceRevocation,
        &entity,
        serde_json::to_value(&real).unwrap(),
    );
    let other = key.revoke("dev-b", "00000000000000b2", 11).unwrap();
    let payload = payload_of(&real);
    Case {
        entity: entity.clone(),
        expected: "00000000000000a1".to_owned(),
        read: |dev| {
            view(dev)
                .revoked
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(",")
        },
        garbled: vec![
            json!({"junk": 1}),
            tampered(&real),
            signed_by_another(KIND_DEVICE_REVOCATION, &payload),
        ],
        // A revocation of another serial under this entity names the wrong entity.
        elsewhere: Some((entity, serde_json::to_value(&other).unwrap())),
    }
}

async fn profile_case(dev: &Dev, key: &UserKey) -> Case {
    let input = ProfileInput {
        display_name: "Real".into(),
        ..ProfileInput::default()
    };
    let published = dev.engine.set_profile(input).await.unwrap();
    let entity = key.user_id().to_string();
    let real = envelope_of(dev, OpKind::Profile, &entity);
    // Verifies, but dated an hour ahead: it must not win.
    let mut ahead = published.clone();
    ahead.display_name = "Ahead".into();
    ahead.issued_at_ms += 3_600_000;
    let ahead = key
        .sign_envelope(KIND_PROFILE, &ahead.to_payload().unwrap())
        .unwrap();
    let payload = payload_of(&real);
    Case {
        entity: entity.clone(),
        expected: published.version.clone(),
        read: |dev| {
            let inner = dev.engine.shared();
            let now = inner.documents.now_ms();
            let found = load_own(&inner.store, &view(dev), now).unwrap();
            found.map(|(p, _)| p.version).unwrap_or_default()
        },
        garbled: vec![
            json!({"junk": 1}),
            tampered(&real),
            signed_by_another(KIND_PROFILE, &payload),
            serde_json::to_value(ahead).unwrap(),
        ],
        elsewhere: Some((
            "someone-else".to_owned(),
            serde_json::to_value(&real).unwrap(),
        )),
    }
}

async fn settings_case(dev: &Dev, key: &UserKey) -> Case {
    let input = IdentitySettingsInput {
        device_visibility: Some(lapis_domain::DeviceVisibility::Name),
        relay: None,
    };
    dev.engine.set_identity_settings(input).await.unwrap();
    let entity = key.user_id().to_string();
    let real = envelope_of(dev, OpKind::IdentitySettings, &entity);
    let version = {
        let bytes = payload_of(&real);
        serde_json::from_slice::<Value>(&bytes).unwrap()["version"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let payload = payload_of(&real);
    Case {
        entity,
        expected: version,
        read: |dev| {
            let inner = dev.engine.shared();
            let now = inner.documents.now_ms();
            let found = load_settings_doc(&inner.store, &view(dev), now).unwrap();
            found.map(|d| d.version).unwrap_or_default()
        },
        garbled: vec![
            json!({"junk": 1}),
            tampered(&real),
            signed_by_another(KIND_IDENTITY_SETTINGS, &payload),
        ],
        elsewhere: Some((
            "someone-else".to_owned(),
            serde_json::to_value(&real).unwrap(),
        )),
    }
}

/// A rotation of `key` to `new`, accepted by `accepter`, at the signed version `version`.
pub(super) fn statement(
    key: &UserKey,
    new: &UserKey,
    accepter: &UserKey,
    version: u8,
) -> SignedEnvelope {
    let record = RotationAccept {
        old_user_id: key.user_id(),
        new_user_id: new.user_id(),
        at_ms: 1,
    };
    let bytes = serde_json::to_vec(&record).unwrap();
    let rotation = KeyRotationPayload {
        version: format!("000000000000000{version}-000000"),
        issued_at_ms: 1,
        old_user_id: key.user_id(),
        new_user_id: new.user_id(),
        new_public_key: base64url_encode(&new.public()),
        at_ms: 1,
        accept: accepter
            .sign_envelope(KIND_KEY_ROTATION_ACCEPT, &bytes)
            .unwrap(),
    };
    key.sign_envelope(KIND_KEY_ROTATION, &rotation.to_payload().unwrap())
        .unwrap()
}

/// A rotation of this key to another, written by hand: the device then holds a replaced key.
async fn rotation_case(dev: &Dev, key: &UserKey) -> Case {
    let (new, other) = (UserKey::generate().unwrap(), UserKey::generate().unwrap());
    let real = statement(key, &new, &new, 9);
    let entity = key.user_id().to_string();
    let value = serde_json::to_value(&real).unwrap();
    write(dev, OpKind::KeyRotation, &entity, value.clone());
    // Either would add `other` to the identities the rotations speak of if it verified: one
    // is not signed by the old key, one is not accepted by the key it names.
    let earlier = statement(key, &other, &other, 1);
    let forged = signed_by_another(KIND_KEY_ROTATION, &payload_of(&earlier));
    let unaccepted = serde_json::to_value(statement(key, &other, &new, 1)).unwrap();
    Case {
        entity,
        expected: new.user_id().to_string(),
        read: |dev| {
            let view = view(dev);
            let named: Vec<String> = view.superseded.into_iter().collect();
            if view.replaced {
                named.join(",")
            } else {
                String::new()
            }
        },
        garbled: vec![json!({"junk": 1}), tampered(&real), forged, unaccepted],
        elsewhere: Some(("someone-else".to_owned(), value)),
    }
}

pub(super) async fn case_for(kind: OpKind, dev: &Dev, key: &UserKey) -> Case {
    match kind {
        OpKind::UserKey => user_key_case(key).await,
        OpKind::DeviceCertificate => certificate_case(dev, key).await,
        OpKind::DeviceRevocation => revocation_case(dev, key).await,
        OpKind::Profile => profile_case(dev, key).await,
        OpKind::IdentitySettings => settings_case(dev, key).await,
        OpKind::KeyRotation => rotation_case(dev, key).await,
        other => panic!("{} is not a signed kind", other.as_str()),
    }
}
