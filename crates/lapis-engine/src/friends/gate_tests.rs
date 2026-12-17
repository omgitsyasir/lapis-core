use lapis_domain::{FriendState, KIND_PRESENCE, KIND_PROFILE, KIND_RELAY_REQUEST, KIND_STATS};
use serde_json::json;

use super::super::support_tests::{Other, ready};
use crate::user_documents::receive::Received;

#[tokio::test]
async fn a_pending_user_gets_the_profile_cached_and_presence_and_stats_dropped() {
    let (dev, clock) = ready().await;
    for state in [FriendState::Incoming, FriendState::Outgoing] {
        let other = Other::new();
        other.add(&dev, state, &[]);
        let profile = json!({
            "version": "0000000000000002-000000",
            "issuedAtMs": clock.now_ms(),
            "displayName": "Ada",
            "statusText": "",
            "storeIds": [],
            "relay": {"profile": false, "stats": false},
        });
        let bytes = other.wire(KIND_PROFILE, &serde_json::to_vec(&profile).unwrap());
        let taken = other.send(&dev, &bytes).await.unwrap();
        assert!(matches!(taken, Received::Stored { .. }), "{state:?}");
        for kind in [KIND_PRESENCE, KIND_STATS, KIND_RELAY_REQUEST] {
            let got = other.send(&dev, &other.wire(kind, b"{}")).await.unwrap();
            assert_eq!(got, Received::Dropped, "{state:?} {kind}");
        }
        let held = dev
            .engine
            .friend_documents(other.id.as_str())
            .await
            .unwrap();
        assert_eq!(held.profile.unwrap().display_name, "Ada");
        assert!(held.presence.is_none() && held.stats.is_none());
    }
    // A friend's are read: an empty one is refused, not dropped.
    let friend = Other::new();
    friend.add(&dev, FriendState::Friend, &[]);
    let bytes = friend.wire(KIND_PRESENCE, b"{}");
    assert!(friend.send(&dev, &bytes).await.is_err());
}
