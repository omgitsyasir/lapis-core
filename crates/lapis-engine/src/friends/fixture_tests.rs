//! The `friend.*` fixtures of the sidecar protocol against what the engine writes and reads.

use serde_json::Value;

use super::inbox::{Note, read};
use super::sidecar::send_params;
use super::sidecar_tests::message_of;
use super::transport::FriendSend;

/// The `friend.send` fixture is what the engine writes, and every notification what it reads.
/// `send-own.json` is the scope the engine does not send.
#[test]
fn the_friend_fixtures_are_what_the_engine_writes_and_reads() {
    let send: Value = serde_json::from_str(include_str!(
        "../../../../protocol/v1/fixtures/sidecar/friends/send.json"
    ))
    .unwrap();
    let params = &send["exchange"][0]["send"]["params"];
    let written = FriendSend {
        user_id: serde_json::from_value(params["userId"].clone()).unwrap(),
        transports: serde_json::from_value(params["transportIds"].clone()).unwrap(),
        message: message_of(params),
        ttl_seconds: params["ttlSeconds"].as_u64().map(|t| t as u32),
    };
    assert_eq!(&send_params(&written), params);
    let said: Value = serde_json::from_str(include_str!(
        "../../../../protocol/v1/fixtures/sidecar/friends/notifications.json"
    ))
    .unwrap();
    let read_step = |step: usize| {
        let line = &said["exchange"][step]["expect"];
        read(line["method"].as_str().unwrap(), line["params"].clone())
    };
    assert!(matches!(read_step(0), Some(Note::TransportIds(_))));
    assert!(matches!(read_step(1), Some(Note::Received { .. })));
}
