//! The message an own device sends about itself, and the table that keeps what it said.

use lapis_domain::{OwnDeviceState, PresenceState};
use serde_json::Value;

use super::{OwnDevices, accept_own_presence, build_own_presence};
use crate::test_support::request;
use crate::user_documents::link_tests::seed_game;
use crate::user_documents::presence_build::own_state;
use crate::user_identity::api::require_ready;
use crate::user_identity::test_support::{Dev, pair};

fn state(device: &str, issued_at_ms: i64) -> OwnDeviceState {
    OwnDeviceState {
        device_id: device.to_owned(),
        os: String::new(),
        name: String::new(),
        state: PresenceState::Online,
        game: None,
        run_started_ms: None,
        private: false,
        issued_at_ms,
    }
}

#[test]
fn the_table_keeps_the_newest_version_and_drops_what_is_past_its_time() {
    let mut table = OwnDevices::default();
    let now = 10_000_000;
    assert!(table.put("0000000000000002-000000", state("d1", now), now));
    // An older or equal version never replaces it.
    assert!(!table.put("0000000000000001-000000", state("d1", now), now));
    assert!(!table.put("0000000000000002-000000", state("d1", now), now));
    // The same state in a newer message is kept, and says nothing changed.
    assert!(!table.put("0000000000000003-000000", state("d1", now), now));
    let mut other = state("d1", now);
    other.private = true;
    assert!(table.put("0000000000000004-000000", other, now));
    assert_eq!(table.states().len(), 1);
    // Twenty minutes and a moment later it is gone when the next one comes in.
    let later = now + 20 * 60_000 + 1;
    assert!(table.put("0000000000000005-000000", state("d2", later), later));
    assert_eq!(table.states().len(), 1);
    assert_eq!(table.states()[0].device_id, "d2");
}

#[tokio::test]
async fn the_message_names_this_device_and_never_a_private_game() {
    let mut game = None;
    let dev = Dev::seeded(|bed| {
        game = Some(seed_game(bed, 100, "providera:100", "Example Game", 60, 3));
    })
    .await;
    dev.engine.create_identity().await.unwrap();
    let inner = dev.engine.shared();
    let view = require_ready(&inner).unwrap();
    let json = |dev_state: &OwnDeviceState| -> Value {
        let envelope = build_own_presence(&inner, &view, dev_state).unwrap();
        assert_eq!(envelope.kind, "ownPresence");
        serde_json::from_slice(&envelope.payload_bytes().unwrap()).unwrap()
    };
    let idle = json(&own_state(&inner).unwrap());
    assert_eq!(idle["deviceId"], dev.id.as_str());
    assert_eq!(idle["state"], "online");
    assert!(idle.get("game").is_none() && idle.get("private").is_none());

    let mut private = request(game.unwrap());
    private.attributes.insert("private".into(), "true".into());
    dev.engine.launch(private).await.unwrap();
    let hidden = json(&own_state(&inner).unwrap());
    assert_eq!(hidden["state"], "online");
    assert_eq!(hidden["private"], true);
    assert!(hidden.get("game").is_none() && hidden.get("runStartedAtMs").is_none());
    assert!(!hidden.to_string().contains("providera"));
}

#[tokio::test]
async fn an_older_message_never_replaces_a_newer_one() {
    let (a1, a2) = pair().await;
    let (one, two) = (a1.engine.shared(), a2.engine.shared());
    let sender = require_ready(&one).unwrap();
    let receiver = require_ready(&two).unwrap();
    let mut first = own_state(&one).unwrap();
    let older = build_own_presence(&one, &sender, &first).unwrap();
    first.private = true;
    let newer = build_own_presence(&one, &sender, &first).unwrap();
    assert!(accept_own_presence(&two, &receiver, &a1.id, &newer).unwrap());
    assert!(!accept_own_presence(&two, &receiver, &a1.id, &older).unwrap());
    let held = two.documents.other_devices();
    assert!(held[0].private);
}
