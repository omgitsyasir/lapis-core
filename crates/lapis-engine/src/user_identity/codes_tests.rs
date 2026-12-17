use lapis_domain::IdentityFormatError;
use lapis_store::StoreError;

use super::codes::IdentityError;
use crate::EngineError;

#[test]
fn every_error_has_its_documented_code() {
    let pairs = [
        (IdentityError::None, "identity.none"),
        (IdentityError::Exists, "identity.exists"),
        (IdentityError::JoinExpired, "identity.joinExpired"),
        (IdentityError::BadGrant, "identity.badGrant"),
        (IdentityError::BadKit, "identity.badKit"),
        (IdentityError::WeakPassphrase, "identity.weakPassphrase"),
        (IdentityError::Revoked, "identity.revoked"),
        (IdentityError::Keychain("x".into()), "identity.keychain"),
        (
            IdentityError::InvalidTransportIds("x".into()),
            "identity.invalidTransportIds",
        ),
        (IdentityError::BadSignature, "identity.badSignature"),
        (IdentityError::CodeMismatch, "join.codeMismatch"),
        (IdentityError::Cancelled, "join.cancelled"),
        (IdentityError::Stale, "join.stale"),
        (IdentityError::TooMany, "join.tooMany"),
        (IdentityError::Random, "internal"),
        (
            IdentityError::Format(IdentityFormatError::BadKit),
            "internal",
        ),
        (
            IdentityError::Store(StoreError::ThisDevice),
            "sync.thisDevice",
        ),
    ];
    for (error, code) in pairs {
        assert_eq!(EngineError::from(error).code, code);
    }
}

#[test]
fn an_engine_error_passes_through_unchanged() {
    let inner = EngineError::from(StoreError::ThisDevice);
    let error = EngineError::from(IdentityError::Engine(inner.clone()));
    assert_eq!(error, inner);
}

#[test]
fn a_keychain_message_names_no_secret() {
    let error = IdentityError::from(lapis_extensions::SecretStoreError::Unavailable(
        "locked".into(),
    ));
    assert_eq!(
        error.to_string(),
        "the system keychain failed: the system keychain is unavailable: locked"
    );
}

#[test]
fn a_cancelled_request_says_why() {
    let error = EngineError::from(IdentityError::Cancelled);
    assert_eq!(error.code, "join.cancelled");
    assert_eq!(
        error.data,
        Some(serde_json::json!({"reason": "codeMismatch"}))
    );
}
