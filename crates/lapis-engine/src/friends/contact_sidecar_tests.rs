//! What a fake `Service` sidecar says of who is connected and reached.

use serde_json::{Value, json};

use super::contact_tests::{quiet, told};
use super::dispatch_tests::{friend, send};
use super::sidecar_tests::{calls, rig};
use super::support_tests::tid;
use crate::test_poll::eventually;
use crate::test_service::{Reply, SVC};
use crate::user_documents::sink::Audience;

#[tokio::test]
async fn the_sidecar_says_who_is_connected_until_it_is_gone() {
    let rig = rig().await;
    friend(&rig, &[("f", &["peer-b"])]);
    let mut events = rig.engine.subscribe();
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../protocol/v1/fixtures/sidecar/friends/notifications.json"
    ))
    .unwrap();
    let line = &fixture["exchange"][2]["expect"];
    let method = line["method"].as_str().unwrap();
    assert_eq!(method, "friend.peerSeen");

    let offline = json!({
        "transport": tid("peer-b"),
        "online": false,
        "lastSeenAtMs": chrono::Utc::now().timestamp_millis(),
    });
    rig.sidecar.say(method, offline);
    assert!(
        quiet(&mut events).await,
        "a time of last contact is no contact"
    );
    rig.sidecar.say(method, line["params"].clone());

    assert_eq!(told(&mut events).await, (true, None));
    rig.engine.set_enabled(SVC, false).await.unwrap();
    assert_eq!(told(&mut events).await, (false, None));
    rig.engine.shutdown().await;
}

#[tokio::test]
async fn a_delivered_send_makes_the_device_direct_and_nobody_online() {
    let rig = rig().await;
    let results = json!({ "results": [
        { "transport": tid("t1"), "state": "delivered" },
        { "transport": tid("t2"), "state": "queued" },
        { "transport": tid("zz"), "state": "delivered" },
    ] });
    rig.sidecar.reply("friend.send", Reply::Result(results));
    let other = friend(&rig, &[("f", &["t1"]), ("g", &["t2"])]);

    send(&rig, Audience::User(other.id.clone()), b"m", None);

    calls(&rig, "friend.send", 1).await;
    let direct = || async {
        let friends = rig.engine.friends().await.unwrap();
        friends[0].devices[0].direct
    };
    eventually("the direct device", direct).await;
    let friends = rig.engine.friends().await.unwrap();
    assert!(!friends[0].online);
    let inner = rig.engine.shared();
    assert!(
        !inner.friends.contacts.direct(&[tid("zz")]),
        "not asked for"
    );
    rig.engine.shutdown().await;
}
