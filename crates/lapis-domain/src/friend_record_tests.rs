use serde_json::json;

use super::*;
use crate::base64url_encode;

#[test]
fn a_friend_field_entity_round_trips() {
    let user = UserId::from_public_key(&[1; 32]);
    for field in FriendField::ALL {
        let entity = field.entity(&user);
        assert_eq!(entity, format!("{user}/{}", field.as_str()));
        let parsed = FriendField::parse_entity(&entity);
        assert_eq!(parsed, Some((user.clone(), field)));
    }
    for bad in [
        user.to_string(),
        format!("{user}/"),
        format!("{user}/colour"),
        "someone/state".to_owned(),
    ] {
        assert_eq!(FriendField::parse_entity(&bad), None, "{bad}");
    }
}

#[test]
fn a_friend_field_value_has_its_shape() {
    let user = UserId::from_public_key(&[1; 32]);
    let envelope = |kind: &str| {
        serde_json::to_value(SignedEnvelope::new(kind, user.clone(), b"{}", &[0; 64])).unwrap()
    };
    for state in FriendState::ALL {
        let value = serde_json::to_value(state).unwrap();
        assert_eq!(value, json!(state.as_str()));
        // A block is its own field, never a state.
        let held = state != FriendState::Blocked;
        assert_eq!(FriendField::State.check_value(&value).is_ok(), held);
    }
    let token_ref = json!({"tokenId": "0a".repeat(16)});
    for (field, value) in [
        (FriendField::Nickname, json!("Sam")),
        (FriendField::AddedAtMs, json!(5)),
        (FriendField::DeviceList, envelope(KIND_DEVICE_LIST)),
        (FriendField::TokenForThem, token_ref),
        (FriendField::TokenFromThem, envelope(KIND_FRIEND_TOKEN)),
        (FriendField::Certificate, envelope(KIND_DEVICE_CERTIFICATE)),
        (FriendField::PublicKey, json!(base64url_encode(&[1; 32]))),
        (
            FriendField::PairTransport,
            json!({"kind": "server", "id": "a"}),
        ),
    ] {
        field.check_value(&value).unwrap();
    }
    for (field, value) in [
        (FriendField::State, json!("none")),
        (FriendField::Nickname, json!(null)),
        (FriendField::AddedAtMs, json!(-1)),
        (FriendField::DeviceList, envelope(KIND_FRIEND_TOKEN)),
        (FriendField::TokenForThem, json!({"tokenId": "x"})),
        (FriendField::TokenFromThem, json!("token")),
        (FriendField::Certificate, envelope(KIND_DEVICE_LIST)),
        (FriendField::PublicKey, json!("AAAA")),
        (
            FriendField::PairTransport,
            json!({"kind": "Server", "id": "a"}),
        ),
    ] {
        assert!(field.check_value(&value).is_err(), "{field:?} {value}");
    }
}

#[test]
fn a_public_key_must_hash_to_the_record_user() {
    let user = UserId::from_public_key(&[1; 32]);
    let own = json!(base64url_encode(&[1; 32]));
    let other = json!(base64url_encode(&[2; 32]));
    FriendField::PublicKey.check_for(&user, &own).unwrap();
    assert_eq!(
        FriendField::PublicKey.check_for(&user, &other),
        Err(DocumentFormatError::at("/publicKey"))
    );
}

#[test]
fn blocked_wins_over_the_state_and_alone_is_a_record() {
    let state = (FriendField::State, json!("friend"));
    let blocked = (FriendField::Blocked, json!(true));
    let of = |fields: Vec<(FriendField, serde_json::Value)>| {
        effective_friend_state(&fields.into_iter().collect())
    };
    assert_eq!(of(vec![state.clone()]), Some(FriendState::Friend));
    assert_eq!(of(vec![state, blocked.clone()]), Some(FriendState::Blocked));
    assert_eq!(of(vec![blocked]), Some(FriendState::Blocked));
    assert_eq!(of(vec![(FriendField::DeferredUntilMs, json!(5))]), None);
    assert!(FriendField::Blocked.check_value(&json!(false)).is_err());
    FriendField::DeferredUntilMs.check_value(&json!(5)).unwrap();
    assert!(
        FriendField::DeferredUntilMs
            .check_value(&json!(-1))
            .is_err()
    );
}
