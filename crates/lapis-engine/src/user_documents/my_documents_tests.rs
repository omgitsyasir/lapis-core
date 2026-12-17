//! `my_documents`: the profile as set, the first presence and stats the publisher made.

use serde_json::json;

use crate::ProfileInput;
use crate::user_identity::test_support::Dev;

#[tokio::test]
async fn right_after_create_identity_there_is_no_profile_and_empty_stats() {
    use crate::user_documents::link_tests::first_publication;
    let dev = Dev::new().await;
    assert_eq!(
        dev.engine.my_documents().await.unwrap_err().code,
        "identity.none"
    );
    dev.engine.create_identity().await.unwrap();
    first_publication(&dev.engine).await;
    let mine = dev.engine.my_documents().await.unwrap();
    assert!(mine.profile.is_none());
    // Online with no game, and no device list of more than this device.
    let presence = mine.presence.unwrap();
    assert_eq!(presence.state, lapis_domain::PresenceState::Online);
    assert!(presence.game.is_none());
    assert_eq!(presence.devices.as_ref().map(Vec::len), Some(1));
    assert_eq!(presence.last_seen_ms, presence.issued_at_ms);
    assert!(mine.stats.games.is_empty());
    assert_eq!(mine.stats.total_seconds, 0);
    assert!(mine.stats.recent.is_empty());
    let published = mine.published_at_ms.unwrap();
    assert!(published >= presence.issued_at_ms);
    assert!(published >= mine.stats.issued_at_ms);
}

#[tokio::test]
async fn the_profile_appears_after_set_profile() {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    let input = ProfileInput {
        display_name: "Ada".into(),
        ..ProfileInput::default()
    };
    dev.engine.set_profile(input).await.unwrap();
    crate::user_documents::link_tests::first_publication(&dev.engine).await;
    let mine = serde_json::to_value(dev.engine.my_documents().await.unwrap()).unwrap();
    assert_eq!(mine["profile"]["displayName"], "Ada");
    assert_eq!(
        mine["profile"]["relay"],
        json!({"profile": true, "stats": true})
    );
    assert_eq!(mine["presence"]["state"], "online");
    assert!(mine["publishedAtMs"].is_i64());
    assert_eq!(mine["stats"]["totalSeconds"], 0);
}

#[tokio::test]
async fn opening_creates_no_document_key_or_op() {
    use lapis_domain::OpKind;
    let dev = Dev::new().await;
    assert!(dev.entries().is_empty());
    let store = &dev.engine.shared().store;
    for kind in [
        OpKind::Profile,
        OpKind::IdentitySettings,
        OpKind::KeyRotation,
    ] {
        assert!(store.identity_all_versions(kind).unwrap().is_empty());
    }
    let (presence, stats) = dev.engine.shared().documents.published();
    assert!(presence.is_none() && stats.is_none());
}
