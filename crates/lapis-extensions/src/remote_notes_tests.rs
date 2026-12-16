use lapis_domain::{RemoteAction, RemoteState};
use serde_json::json;

use super::*;

#[test]
fn every_documented_notification_is_read() {
    let authorized = read_note(
        "authorized",
        &json!({"remoteId": "r1", "ok": false, "message": "denied"}),
    );
    assert_eq!(
        authorized,
        Ok(Note::Authorized(Authorized {
            remote_id: "r1".into(),
            ok: false,
            message: Some("denied".into())
        }))
    );
    assert_eq!(
        read_note("remoteChanged", &json!({"remoteId": "r1"})),
        Ok(Note::RemoteChanged {
            remote_id: "r1".into()
        })
    );
    let status = read_note(
        "statusChanged",
        &json!({"remoteId": "r1", "state": "authRequired", "action": "authorize", "extra": 1}),
    );
    let Ok(Note::StatusChanged { remote_id, status }) = status else {
        panic!("{status:?}")
    };
    assert_eq!(remote_id, "r1");
    assert_eq!(
        (status.state, status.action),
        (RemoteState::AuthRequired, Some(RemoteAction::Authorize))
    );
    assert_eq!(
        read_note(
            "progress",
            &json!({"requestId": 9, "bytesDone": 5, "bytesTotal": 10})
        ),
        Ok(Note::Progress(Progress {
            request_id: 9,
            bytes_done: 5,
            bytes_total: Some(10)
        }))
    );
    assert_eq!(
        read_note("progress", &json!({"requestId": 9, "bytesDone": 5})),
        Ok(Note::Progress(Progress {
            request_id: 9,
            bytes_done: 5,
            bytes_total: None
        }))
    );
    assert_eq!(
        read_note("log", &json!({"line": "hello"})),
        Ok(Note::Log {
            line: "hello".into()
        })
    );
}

#[test]
fn a_log_line_is_cut_to_8_kib_on_a_character_boundary() {
    let long = "é".repeat(5000);
    let Ok(Note::Log { line }) = read_note("log", &json!({"line": long})) else {
        panic!()
    };
    assert_eq!(line.len(), 8192);
}

#[test]
fn an_unknown_notification_is_passed_on_unchanged() {
    let params = json!({"a": [1, 2]});
    assert_eq!(
        read_note("x.peerSeen", &params),
        Ok(Note::Other {
            method: "x.peerSeen".into(),
            params
        })
    );
    assert!(matches!(
        read_note("x.none", &json!(null)),
        Ok(Note::Other { .. })
    ));
}

#[test]
fn a_known_notification_with_bad_params_is_an_error() {
    assert!(read_note("authorized", &json!({"remoteId": "r1"})).is_err());
    assert!(read_note("authorized", &json!({"ok": true})).is_err());
    assert!(read_note("remoteChanged", &json!({})).is_err());
    assert!(read_note("remoteChanged", &json!(null)).is_err());
    assert!(
        read_note(
            "statusChanged",
            &json!({"remoteId": "r1", "state": "great"})
        )
        .is_err()
    );
    assert!(read_note("statusChanged", &json!({"state": "ok"})).is_err());
    assert!(read_note("progress", &json!({"requestId": "9", "bytesDone": 5})).is_err());
    assert!(read_note("progress", &json!({"requestId": 9})).is_err());
    assert!(read_note("log", &json!({})).is_err());
}
