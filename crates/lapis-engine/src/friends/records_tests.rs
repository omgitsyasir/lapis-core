use lapis_domain::{FriendField, FriendState, base64url_encode};
use serde_json::json;

use super::super::support_tests::{Other, ready, record, tid};
use super::{certificates, transports};

#[tokio::test]
async fn the_pairing_transport_stands_in_until_a_certificate_names_one() {
    let (dev, _clock) = ready().await;
    let friend = Other::new();
    friend.add(&dev, FriendState::Outgoing, &[]);
    let store = &dev.engine.shared().store;
    let paired = [(FriendField::PairTransport, Some(json!(tid("paired"))))];
    store.write_friend_fields(&friend.id, &paired).unwrap();
    let held = record(&dev, &friend.id).unwrap();
    assert_eq!(transports(store, &held).unwrap(), [tid("paired")]);
    friend.hold_certificate(&dev, "a");
    let held = record(&dev, &friend.id).unwrap();
    assert_eq!(transports(store, &held).unwrap(), [tid("a")]);
}

#[tokio::test]
async fn a_record_takes_only_the_key_of_its_user_and_verifies_with_it() {
    let (dev, _clock) = ready().await;
    let (friend, third) = (Other::new(), Other::new());
    friend.add(&dev, FriendState::Friend, &[("a", &["t1"])]);
    let store = &dev.engine.shared().store;
    let other_key = json!(base64url_encode(&third.key.public()));
    let change = [(FriendField::PublicKey, Some(other_key))];
    assert!(store.write_friend_fields(&friend.id, &change).is_err());
    // Without a registered peer the record's own key still verifies the list.
    store.remove_peer(&friend.id).unwrap();
    let held = record(&dev, &friend.id).unwrap();
    assert_eq!(held.public_key, Some(friend.key.public()));
    assert_eq!(certificates(store, &held).unwrap().len(), 1);
}
