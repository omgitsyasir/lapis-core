//! The codes of the documents and what they carry.

use lapis_domain::{AvatarProblem, DocumentFormatError};
use serde_json::json;

use super::DocumentError;
use crate::EngineError;

fn engine(error: DocumentError) -> EngineError {
    error.into()
}

#[test]
fn every_code_is_the_stable_string_the_docs_list() {
    let invalid = engine(DocumentError::Invalid {
        paths: vec!["/displayName".into(), "/storeIds/3/id".into()],
    });
    assert_eq!(invalid.code, "document.invalid");
    assert_eq!(
        invalid.data.unwrap(),
        json!({"paths": ["/displayName", "/storeIds/3/id"]})
    );
    assert_eq!(engine(DocumentError::TooLarge).code, "document.tooLarge");
    assert_eq!(
        engine(DocumentError::FriendsTooLarge).code,
        "friends.tooLarge"
    );
    for (error, code) in [
        (DocumentError::BadSignature, "document.badSignature"),
        (DocumentError::Stale, "document.stale"),
        (DocumentError::FriendsUnknown, "friends.unknown"),
        (DocumentError::RotationMismatch, "friends.rotationMismatch"),
    ] {
        let error = engine(error);
        assert_eq!(error.code, code);
        assert!(error.data.is_none() && error.message.len() < 80);
    }
    assert_eq!(super::RATE_LIMITED, "friends.rateLimited");
    let unknown = engine(DocumentError::AvatarUnknown);
    assert_eq!(unknown.code, "avatar.unknown");
    assert!(unknown.data.is_none());
    let reasons = [
        (AvatarProblem::BadMagic, "badMagic"),
        (AvatarProblem::TooLarge, "tooLarge"),
        (AvatarProblem::Dimensions, "dimensions"),
        (AvatarProblem::Truncated, "truncated"),
        (AvatarProblem::Unsupported, "unsupported"),
        (AvatarProblem::HashMismatch, "hashMismatch"),
    ];
    for (problem, reason) in reasons {
        let error = engine(DocumentError::Avatar(problem));
        assert_eq!(error.code, "avatar.invalid");
        assert_eq!(error.data.unwrap(), json!({"reason": reason}));
    }
}

#[test]
fn the_paths_are_json_pointers_and_no_message_holds_content() {
    let format = DocumentFormatError::Invalid {
        paths: vec!["/statusText".into()],
    };
    match DocumentError::from(format) {
        DocumentError::Invalid { paths } => assert_eq!(paths, ["/statusText"]),
        other => panic!("{other:?}"),
    }
    let too_large = DocumentError::from(DocumentFormatError::TooLarge { bytes: 99_999 });
    assert!(matches!(too_large, DocumentError::TooLarge));
    for error in [
        DocumentError::Invalid {
            paths: vec!["/displayName".into()],
        },
        DocumentError::TooLarge,
        DocumentError::AvatarUnknown,
        DocumentError::Avatar(AvatarProblem::Truncated),
    ] {
        let message = engine(error).message;
        assert!(message.len() < 80, "{message}");
        assert!(!message.contains("/displayName"), "{message}");
    }
}
