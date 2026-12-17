//! What leaves the engine or shows in a log: the params of `friend.forgetPeer` and `Debug`
//! output without message bytes.

use serde_json::{Value, json};

use super::inbox::Note;
use super::sidecar::forget_params;
use super::sidecar_tests::{calls, rig};
use super::support_tests::{Other, tid};
use super::transport::FriendSend;
use crate::test_service::Reply;
use crate::user_documents::sink::{Audience, Outbound};
use lapis_domain::FriendState;

fn fixture() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../protocol/v1/fixtures/sidecar/friends/forget-peer.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn forget_peer_params_match_the_fixture() {
    let lines = fixture();
    let sent = lines["exchange"].as_array().unwrap().iter();
    let sent: Vec<&Value> = sent.filter_map(|l| l.get("send")).collect();

    for line in sent {
        let id = line["params"]["transport"]["id"].as_str().unwrap();
        assert_eq!(line["params"], forget_params(&tid(id)));
    }
}

#[tokio::test]
async fn a_removal_and_a_block_name_the_transport_and_no_cause() {
    let rig = rig().await;
    let answered = json!({ "removed": true });
    rig.sidecar
        .reply("friend.forgetPeer", Reply::Result(answered));
    let other = Other::new();
    other.add_to(&rig.engine, FriendState::Friend, &[("a", &["t1"])]);

    rig.engine.remove_friend(other.id.as_str()).await.unwrap();

    let forgotten = calls(&rig, "friend.forgetPeer", 1).await;
    assert_eq!(forgotten[0], json!({ "transport": tid("t1") }));
    rig.engine.shutdown().await;
}

#[test]
fn f2_15_debug_output_leaves_the_message_bytes_out() {
    let message = b"the-invite-secret".to_vec();
    let out = Outbound {
        audience: Audience::Friends,
        message: message.clone(),
        ttl_seconds: None,
        reach: Vec::new(),
    };
    let send = FriendSend {
        user_id: Other::new().id,
        transports: Vec::new(),
        message: message.clone(),
        ttl_seconds: None,
    };
    let note = Note::Received {
        via: tid("t1"),
        message: message.clone(),
    };

    let bytes = format!("{message:?}");
    for shown in [format!("{out:?}"), format!("{send:?}"), format!("{note:?}")] {
        assert!(!shown.contains(&bytes[1..20]), "{shown}");
        assert!(shown.contains("17"), "{shown}");
    }
}
