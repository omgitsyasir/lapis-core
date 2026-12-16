use lapis_launch::LaunchError;
use lapis_store::StoreError;
use serde_json::{json, to_value};
use uuid::Uuid;

use super::*;

#[test]
fn the_sync_codes_come_from_what_failed_underneath() {
    let missing = |entity| StoreError::NotFound {
        entity,
        id: "x".to_owned(),
    };
    assert_eq!(EngineError::from(missing("alias")).code, "sync.notAnAlias");
    let pending = EngineError::from(missing("pending action"));
    assert_eq!(pending.code, "sync.actionNotPending");
    assert_eq!(
        EngineError::from(missing("save node")).code,
        "saves.snapshotMissing"
    );
    assert_eq!(EngineError::from(missing("game")).code, "game.notFound");
    assert_eq!(
        EngineError::from(StoreError::ThisDevice).code,
        "sync.thisDevice"
    );
    let action = LaunchError::ActionPending("play".to_owned());
    assert_eq!(EngineError::from(action).code, "launch.actionPending");
}

#[test]
fn a_missing_blob_says_whether_asking_again_may_help() {
    let from_saves = EngineError::from(SavesError::MissingBlob("ab".to_owned()));
    assert_eq!(from_saves.code, "sync.blobMissing");
    assert_eq!(
        to_value(&from_saves).unwrap()["data"],
        json!({ "retryable": false })
    );
    let through_launch = LaunchError::Saves(SavesError::MissingBlob("ab".to_owned()));
    assert_eq!(EngineError::from(through_launch).data, from_saves.data);
    assert_eq!(
        EngineError::blob_missing("ab", true).data,
        Some(json!({ "retryable": true }))
    );
    let plain = EngineError::from(StoreError::AlreadyRunning(Uuid::nil()));
    assert!(to_value(&plain).unwrap().get("data").is_none());
}

#[test]
fn a_failed_pass_names_the_remotes_own_code() {
    let error = EngineError::from(TransportError {
        code: "remote.quota-exceeded".to_owned(),
        message: "full".to_owned(),
        retryable: false,
    });
    assert_eq!(error.code, "sync.remoteFailed");
    assert_eq!(error.message, "full");
    assert_eq!(error.data, Some(json!({ "code": "remote.quota-exceeded" })));
}
