//! The presence a device builds: its runs, the visibility, and the other own devices.

use lapis_domain::{
    DeviceVisibility, IdentitySettingsInput, PresencePayload, PresenceState, SignedEnvelope,
};

use super::{own_state, publish_presence};
use crate::user_documents::link_tests::{
    FakeLink, Recorder, envelope_of, first_publication, seed_game,
};
use crate::user_documents::own_presence::{accept_own_presence, build_own_presence};
use crate::user_documents::publisher::Sent;
use crate::user_documents::sink::Audience;
use crate::user_identity::api::require_ready;
use crate::user_identity::test_support::{Dev, TestClock, pair};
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

#[tokio::test]
async fn presence_goes_to_the_friends_and_ownpresence_to_the_own_devices_only() {
    let (dev, _) = with_game().await;
    let recorder = Recorder::new();
    dev.engine.shared().documents.attach_sink(recorder.clone());
    now_presence(&dev.engine);
    let sent = recorder.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(recorder.count(&Audience::Friends, "presence"), 1);
    assert_eq!(recorder.count(&Audience::OwnDevices, "ownPresence"), 1);
    let envelope = envelope_of(&sent[1]);
    assert_eq!(envelope.kind, "presence");
}

/// A joins B's identity; both attached to one link, with a private run or a public one on B.
async fn two_devices(
    private: bool,
) -> (Dev, Dev, std::sync::Arc<FakeLink>, usize, usize, uuid::Uuid) {
    let (a1, a2) = pair().await;
    let game = seed_on(&a2, 100);
    let link = FakeLink::new();
    let one = link.attach(&a1.engine).await;
    let two = link.attach(&a2.engine).await;
    first_publication(&a1.engine).await;
    first_publication(&a2.engine).await;
    a2.engine.launch(launch_with(game, private)).await.unwrap();
    (a1, a2, link, one, two, game)
}

fn seed_on(dev: &Dev, app: u64) -> uuid::Uuid {
    // The data folder is open already: the game record is written by a second handle.
    dev.bed.seed(app, |game| {
        game.canonical_id = lapis_domain::CanonicalId::parse("providera:100").unwrap();
        game.title = "Example Game".to_owned();
    })
}

#[tokio::test]
async fn two_own_devices_merge_to_one_presence() {
    let (a1, a2, link, _one, _two, _game) = two_devices(false).await;
    let theirs = now_presence(&a2.engine);
    assert!(link.pump().await);
    let merged = now_presence(&a1.engine);
    // A1 learned that A2 is in a game, and says the same as A2.
    assert_eq!(merged.state, PresenceState::InGame);
    assert_eq!(merged.game, theirs.game);
    assert_eq!(merged.devices.as_ref().map(Vec::len), Some(2));
    assert_eq!(theirs.devices.as_ref().map(Vec::len), Some(1));
    let states: Vec<_> = merged.devices.unwrap().iter().map(|d| d.state).collect();
    assert!(states.contains(&PresenceState::InGame) && states.contains(&PresenceState::Online));
    // The versions are the HLC texts; the later one is greater.
    assert!(merged.version > theirs.version || merged.issued_at_ms >= theirs.issued_at_ms);
}

#[tokio::test]
async fn a_private_run_on_another_device_is_online_with_no_game_everywhere() {
    let (a1, a2, link, _one, _two, _game) = two_devices(true).await;
    let theirs = now_presence(&a2.engine);
    assert_eq!(theirs.state, PresenceState::Online);
    link.pump().await;
    let merged = now_presence(&a1.engine);
    assert_eq!(merged.state, PresenceState::Online);
    assert!(merged.game.is_none());
    assert!(
        merged
            .devices
            .unwrap()
            .iter()
            .all(|d| d.state == PresenceState::Online && d.game.is_none())
    );
}

#[tokio::test]
async fn an_ownpresence_older_than_20_minutes_stops_counting() {
    let clock = TestClock::new();
    let a1 = Dev::with(|config| config.clock = clock.clone()).await;
    a1.engine.create_identity().await.unwrap();
    let kit = a1
        .engine
        .export_recovery_kit(crate::user_identity::test_support::PASSPHRASE.into())
        .await
        .unwrap();
    let a2 = Dev::new().await;
    a2.engine
        .restore_identity(
            kit.text,
            crate::user_identity::test_support::PASSPHRASE.into(),
        )
        .await
        .unwrap();
    crate::user_identity::test_support::exchange(&a1.engine, &a2.engine).await;
    let link = FakeLink::new();
    link.attach(&a1.engine).await;
    link.attach(&a2.engine).await;
    now_presence(&a2.engine);
    assert!(link.pump().await);
    assert_eq!(now_presence(&a1.engine).devices.unwrap().len(), 2);

    clock.advance_ms(21 * 60_000);
    assert_eq!(now_presence(&a1.engine).devices.unwrap().len(), 1);
}

fn own_message(engine: &LapisEngine, claims_device: &str) -> SignedEnvelope {
    let inner = engine.shared();
    let view = require_ready(&inner).unwrap();
    let mut state = own_state(&inner).unwrap();
    state.device_id = claims_device.to_owned();
    build_own_presence(&inner, &view, &state).unwrap()
}

#[tokio::test]
async fn a_forged_ownpresence_is_ignored() {
    let (a1, a2) = pair().await;
    let inner = a2.engine.shared();
    let view = require_ready(&inner).unwrap();
    let take = |from: &str, envelope: &SignedEnvelope| {
        accept_own_presence(&inner, &view, from, envelope).unwrap()
    };
    // A device only reports itself: A1 speaking for a device it is not.
    assert!(!take(&a1.id, &own_message(&a1.engine, "some-other-device")));
    // A device without a live certificate.
    assert!(!take("ghost", &own_message(&a1.engine, "ghost")));
    // Naming this device itself.
    assert!(!take(&a2.id, &own_message(&a1.engine, &a2.id)));
    // Another user's key.
    let stranger = Dev::new().await;
    stranger.engine.create_identity().await.unwrap();
    assert!(!take(&a1.id, &own_message(&stranger.engine, &a1.id)));
    assert!(inner.documents.other_devices().is_empty());
    // The genuine one is taken in.
    assert!(take(&a1.id, &own_message(&a1.engine, &a1.id)));
    assert_eq!(inner.documents.other_devices().len(), 1);
    // The same again changes nothing.
    assert!(!take(&a1.id, &own_message(&a1.engine, &a1.id)));
}
