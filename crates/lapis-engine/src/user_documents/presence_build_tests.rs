//! The presence a device builds: its runs and the visibility.

use lapis_domain::{DeviceVisibility, IdentitySettingsInput, PresencePayload, PresenceState};

use super::publish_presence;
use crate::user_documents::link_tests::{first_publication, seed_game};
use crate::user_documents::publisher::Sent;
use crate::user_identity::test_support::Dev;
use crate::{LapisEngine, LaunchRequestDto};

fn launch_with(game_id: uuid::Uuid, private: bool) -> LaunchRequestDto {
    let mut request = crate::test_support::request(game_id);
    if private {
        request.attributes.insert("private".into(), "true".into());
    }
    request
}

/// A device that has a game `providera:100` installed, with an identity, quiet.
async fn with_game() -> (Dev, uuid::Uuid) {
    let mut id = None;
    let dev = Dev::seeded(|bed| {
        id = Some(seed_game(bed, 100, "providera:100", "Example Game", 60, 3));
    })
    .await;
    dev.engine.create_identity().await.unwrap();
    first_publication(&dev.engine).await;
    (dev, id.unwrap())
}

fn now_presence(engine: &LapisEngine) -> PresencePayload {
    let inner = engine.shared();
    assert_eq!(publish_presence(&inner, true).unwrap(), Sent::Out);
    inner.documents.published().0.unwrap()
}

#[tokio::test]
async fn a_private_run_publishes_online_and_no_game() {
    let (dev, game) = with_game().await;
    dev.engine.launch(launch_with(game, true)).await.unwrap();
    let presence = now_presence(&dev.engine);
    assert_eq!(presence.state, PresenceState::Online);
    assert!(presence.game.is_none());
    let devices = presence.devices.clone().unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].state, PresenceState::Online);
    assert!(devices[0].game.is_none());
    let text = serde_json::to_string(&presence).unwrap();
    assert!(
        !text.contains("providera") && !text.contains("Example"),
        "{text}"
    );
}

#[tokio::test]
async fn a_public_run_publishes_in_game_with_the_canonical_id_and_title() {
    let (dev, game) = with_game().await;
    dev.engine.launch(launch_with(game, false)).await.unwrap();
    let presence = now_presence(&dev.engine);
    assert_eq!(presence.state, PresenceState::InGame);
    let named = presence.game.clone().unwrap();
    assert_eq!(named.canonical_id, "providera:100");
    assert_eq!(named.name, "Example Game");
    let text = serde_json::to_string(&presence).unwrap();
    assert!(!text.contains(&game.to_string()), "a local id is in {text}");
    // The run ending: online again.
    dev.bed.runner.exit(0);
    crate::test_support::wait_until(|| dev.engine.shared().launcher.live_runs().is_empty()).await;
    let after = now_presence(&dev.engine);
    assert_eq!(after.state, PresenceState::Online);
    assert!(after.game.is_none());
}

#[tokio::test]
async fn a_game_the_user_hid_is_not_named() {
    let mut id = None;
    let dev = Dev::seeded(|bed| {
        id = Some(bed.seed(100, |game| game.user.hidden = true));
    })
    .await;
    dev.engine.create_identity().await.unwrap();
    dev.engine
        .launch(launch_with(id.unwrap(), false))
        .await
        .unwrap();
    let presence = now_presence(&dev.engine);
    assert_eq!(presence.state, PresenceState::Online);
    assert!(presence.game.is_none());
}

#[tokio::test]
async fn devices_follow_the_visibility_and_never_carry_an_id() {
    let (dev, _) = with_game().await;
    let set = |visibility| IdentitySettingsInput {
        device_visibility: Some(visibility),
        relay: None,
    };
    let own_id = dev.id.clone();

    let hidden = dev
        .engine
        .set_identity_settings(set(DeviceVisibility::Hidden))
        .await;
    hidden.unwrap();
    assert!(now_presence(&dev.engine).devices.is_none());

    dev.engine
        .set_identity_settings(set(DeviceVisibility::Type))
        .await
        .unwrap();
    let by_type = now_presence(&dev.engine);
    let entry = &by_type.devices.as_ref().unwrap()[0];
    assert!(entry.device_type.is_some() && entry.name.is_none());

    dev.engine
        .set_identity_settings(set(DeviceVisibility::Name))
        .await
        .unwrap();
    let by_name = now_presence(&dev.engine);
    let entry = &by_name.devices.as_ref().unwrap()[0];
    assert!(entry.device_type.is_some() && entry.name.is_some());
    assert!(!serde_json::to_string(&by_name).unwrap().contains(&own_id));
}

#[tokio::test]
async fn nothing_is_published_without_a_ready_identity() {
    let dev = Dev::new().await;
    assert_eq!(
        publish_presence(&dev.engine.shared(), true).unwrap(),
        Sent::NotReady
    );
    assert!(dev.engine.shared().documents.published().0.is_none());
}
