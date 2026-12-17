use serde_json::{Value, json};

use super::*;
use crate::RemoteEncryption;

#[test]
fn a_full_status_is_read() {
    let status = RemoteStatus::from_wire(&json!({
        "state": "authRequired", "code": "remote.auth-required", "action": "authorize",
        "message": "sign in", "usedBytes": 5, "quotaBytes": 10, "detail": {"peers": 2}
    }))
    .unwrap();
    assert_eq!(status.state, RemoteState::AuthRequired);
    assert_eq!(status.code.as_deref(), Some("remote.auth-required"));
    assert_eq!(status.action, Some(RemoteAction::Authorize));
    assert_eq!(status.message.as_deref(), Some("sign in"));
    assert_eq!((status.used_bytes, status.quota_bytes), (Some(5), Some(10)));
    assert_eq!(status.detail, Some(json!({"peers": 2})));
}

#[test]
fn every_state_and_action_spelling_is_read() {
    for (text, state) in [
        ("ok", RemoteState::Ok),
        ("degraded", RemoteState::Degraded),
        ("offline", RemoteState::Offline),
        ("authRequired", RemoteState::AuthRequired),
        ("locked", RemoteState::Locked),
        ("error", RemoteState::Error),
    ] {
        let status = RemoteStatus::from_wire(&json!({"state": text})).unwrap();
        assert_eq!(status.state, state);
        assert_eq!(serde_json::to_value(status.state).unwrap(), json!(text));
    }
    for (text, action) in [
        ("authorize", RemoteAction::Authorize),
        ("editConfig", RemoteAction::EditConfig),
        ("unlock", RemoteAction::Unlock),
        ("create", RemoteAction::Create),
    ] {
        let wire = json!({"state": "locked", "action": text});
        assert_eq!(RemoteStatus::from_wire(&wire).unwrap().action, Some(action));
        assert_eq!(serde_json::to_value(action).unwrap(), json!(text));
    }
}

#[test]
fn an_unknown_or_missing_state_is_an_error() {
    assert!(RemoteStatus::from_wire(&json!({"state": "great"})).is_err());
    assert!(RemoteStatus::from_wire(&json!({"state": 3})).is_err());
    assert!(RemoteStatus::from_wire(&json!({})).is_err());
    assert!(RemoteStatus::from_wire(&json!("ok")).is_err());
}

#[test]
fn unknown_fields_are_ignored_and_bad_ones_dropped() {
    let status = RemoteStatus::from_wire(&json!({
        "state": "ok", "extra": 1, "code": "Bad Code", "action": "dance",
        "usedBytes": -1, "quotaBytes": "many", "detail": [1]
    }))
    .unwrap();
    assert_eq!(
        status,
        RemoteStatus {
            state: RemoteState::Ok,
            ..empty()
        }
    );
}

fn empty() -> RemoteStatus {
    RemoteStatus {
        state: RemoteState::Ok,
        code: None,
        action: None,
        message: None,
        used_bytes: None,
        quota_bytes: None,
        detail: None,
        encryption: None,
    }
}

#[test]
fn an_instance_reports_none_or_end_to_end_and_nothing_else() {
    let read = |wire: Value| RemoteStatus::from_wire(&wire).unwrap().encryption;
    for (file, expected) in [
        (
            include_str!("../../../protocol/v1/fixtures/sidecar/status/ok-endToEnd.json"),
            RemoteEncryption::EndToEnd,
        ),
        (
            include_str!("../../../protocol/v1/fixtures/sidecar/status/ok-none.json"),
            RemoteEncryption::None,
        ),
    ] {
        let fixture: Value = serde_json::from_str(file).unwrap();
        assert_eq!(
            read(fixture["exchange"][1]["expect"]["result"].clone()),
            Some(expected)
        );
    }
    for other in [json!("perInstance"), json!("yes"), json!(true)] {
        assert_eq!(read(json!({"state": "ok", "encryption": other})), None);
    }
    assert_eq!(read(json!({"state": "ok"})), None);
    let status = RemoteStatus::from_wire(&json!({"state": "ok", "encryption": "endToEnd"}));
    let shown = serde_json::to_value(status.unwrap()).unwrap();
    assert_eq!(shown["encryption"], "endToEnd");
}

#[test]
fn codes_follow_the_pattern() {
    for good in ["a", "remote.x", "0-a_b.c", &"a".repeat(64)] {
        assert!(is_code(good), "{good}");
    }
    for bad in ["", ".a", "-a", "A", "a b", &"a".repeat(65), "é"] {
        assert!(!is_code(bad), "{bad}");
    }
    let status = RemoteStatus::from_wire(&json!({"state": "error", "code": "a".repeat(65)}));
    assert_eq!(status.unwrap().code, None);
}

#[test]
fn a_message_is_cut_to_8_kib_on_a_character_boundary() {
    let long = "é".repeat(5000);
    let status = RemoteStatus::from_wire(&json!({"state": "error", "message": long})).unwrap();
    let message = status.message.unwrap();
    assert_eq!(message.len(), 8192);
    assert!(message.chars().all(|c| c == 'é'));
    let odd = format!("a{}", "é".repeat(5000));
    let message = RemoteStatus::from_wire(&json!({"state": "error", "message": odd}))
        .unwrap()
        .message
        .unwrap();
    assert_eq!(message.len(), 8191);
}

#[test]
fn a_detail_is_kept_only_when_a_small_object() {
    let big = json!({"x": "a".repeat(16 * 1024)});
    let status = RemoteStatus::from_wire(&json!({"state": "ok", "detail": big})).unwrap();
    assert_eq!(status.detail, None);
    let edge = json!({"x": "a".repeat(16 * 1024 - 8)});
    let status = RemoteStatus::from_wire(&json!({"state": "ok", "detail": edge.clone()})).unwrap();
    assert_eq!(status.detail, Some(edge));
}

#[test]
fn the_error_helper_and_serde_round_trip() {
    let status = RemoteStatus::error("sync.failed", "no");
    let json = serde_json::to_value(&status).unwrap();
    assert_eq!(
        json,
        json!({"state": "error", "code": "sync.failed", "message": "no"})
    );
    assert_eq!(
        serde_json::from_value::<RemoteStatus>(json).unwrap(),
        status
    );
}
