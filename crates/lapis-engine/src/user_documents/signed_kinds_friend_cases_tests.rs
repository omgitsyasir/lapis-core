//! The guard test's cases for `friendToken`, `invite` and `revokedTokens`.

use lapis_domain::{
    FriendTokenPayload, InviteRecordPayload, InviteState, KIND_FRIEND_TOKEN, KIND_INVITE,
    KIND_REVOKED_TOKENS, OpKind, RevokedTokensPayload,
};
use serde_json::{Value, json};

use super::signed_kinds_cases_tests::{Case, signed_by_another, tampered, view, write};
use crate::friends::{invites::load_invite, tokens::load_revoked, tokens::load_token};
use crate::user_identity::keys::UserKey;
use crate::user_identity::test_support::Dev;

const TOKEN_ID: &str = "0123456789abcdef0123456789abcdef";
const INVITE_ID: &str = "abcdef0123456789abcdef0123456789";

/// Writes the real op at `entity` and builds the newer ones: junk, one with another payload,
/// one signed by a stranger and one under another kind.
fn case(
    dev: &Dev,
    key: &UserKey,
    kind: (OpKind, &str),
    entity: String,
    payload: &[u8],
    read: fn(&Dev) -> String,
    expected: &str,
) -> Case {
    let real = key.sign_envelope(kind.1, payload).unwrap();
    let value = serde_json::to_value(&real).unwrap();
    write(dev, kind.0, &entity, value.clone());
    let mislabelled: Value = {
        let other = key.sign_envelope("somethingElse", payload).unwrap();
        serde_json::to_value(other).unwrap()
    };
    Case {
        entity,
        expected: expected.to_owned(),
        read,
        garbled: vec![
            json!({"junk": 1}),
            tampered(&real),
            signed_by_another(kind.1, payload),
            mislabelled,
        ],
        elsewhere: Some(("someone-else".to_owned(), value)),
    }
}

pub(super) fn token_case(dev: &Dev, key: &UserKey) -> Case {
    let token = FriendTokenPayload {
        issuer: key.user_id(),
        holder: UserKey::generate().unwrap().user_id(),
        token_id: TOKEN_ID.to_owned(),
        issued_at_ms: 7,
    };
    case(
        dev,
        key,
        (OpKind::FriendToken, KIND_FRIEND_TOKEN),
        TOKEN_ID.to_owned(),
        &token.to_payload().unwrap(),
        |dev| {
            let store = &dev.engine.shared().store;
            let token = load_token(store, &view(dev), TOKEN_ID).unwrap();
            token
                .map(|(t, _)| t.issued_at_ms.to_string())
                .unwrap_or_default()
        },
        "7",
    )
}

pub(super) fn invite_case(dev: &Dev, key: &UserKey) -> Case {
    let invite = InviteRecordPayload {
        version: "0000000000000001-000000".to_owned(),
        invite_id: INVITE_ID.to_owned(),
        secret_hash: "a".repeat(64),
        created_at_ms: 1,
        expires_at_ms: 9,
        state: InviteState::Used,
    };
    case(
        dev,
        key,
        (OpKind::Invite, KIND_INVITE),
        INVITE_ID.to_owned(),
        &invite.to_payload().unwrap(),
        |dev| {
            let store = &dev.engine.shared().store;
            let invite = load_invite(store, &view(dev), INVITE_ID).unwrap();
            invite.map(|i| format!("{:?}", i.state)).unwrap_or_default()
        },
        "Used",
    )
}

pub(super) fn revoked_case(dev: &Dev, key: &UserKey) -> Case {
    let list = RevokedTokensPayload {
        version: "0000000000000001-000000".to_owned(),
        issued_at_ms: 1,
        ids: vec![TOKEN_ID.to_owned()],
    };
    case(
        dev,
        key,
        (OpKind::RevokedTokens, KIND_REVOKED_TOKENS),
        key.user_id().to_string(),
        &list.to_payload().unwrap(),
        |dev| {
            let store = &dev.engine.shared().store;
            let list = load_revoked(store, &view(dev)).unwrap();
            list.map(|(l, _)| l.ids.join(",")).unwrap_or_default()
        },
        TOKEN_ID,
    )
}
