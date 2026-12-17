use super::*;

const NOW: i64 = 1_700_000_000_000;

fn game(id: &str) -> GameRef {
    GameRef {
        canonical_id: id.into(),
        name: format!("Game {id}"),
    }
}

fn device(id: &str, os: &str) -> OwnDeviceState {
    OwnDeviceState {
        device_id: id.into(),
        os: os.into(),
        name: format!("{id}-name"),
        state: PresenceState::Online,
        game: None,
        run_started_ms: None,
        private: false,
        issued_at_ms: NOW,
    }
}

fn playing(id: &str, os: &str, game_id: &str, started: i64) -> OwnDeviceState {
    OwnDeviceState {
        state: PresenceState::InGame,
        game: Some(game(game_id)),
        run_started_ms: Some(started),
        ..device(id, os)
    }
}

#[test]
fn merge_rules() {
    let visibility = DeviceVisibility::Type;
    // One device online.
    let own = device("a", "windows");
    let merged = merge_presence(&own, &[], visibility, NOW);
    assert_eq!(merged.state, PresenceState::Online);
    assert_eq!(merged.game, None);

    // A device in a game: inGame with the game of the run that started last.
    let older = playing("b", "linux", "x:1", 100);
    let newer = playing("c", "macos", "x:2", 200);
    let merged = merge_presence(&own, &[older.clone(), newer], visibility, NOW);
    assert_eq!(merged.state, PresenceState::InGame);
    assert_eq!(merged.game, Some(game("x:2")));
    let own_run = playing("a", "windows", "x:0", 300);
    let merged = merge_presence(&own_run, &[older], visibility, NOW);
    assert_eq!(merged.game, Some(game("x:0")));

    // A private run is online with no game, in the state and in its entry.
    let mut secret = playing("b", "linux", "x:9", 900);
    secret.private = true;
    let merged = merge_presence(&own, &[secret.clone()], visibility, NOW);
    assert_eq!(merged.state, PresenceState::Online);
    assert_eq!(merged.game, None);
    let entries = merged.devices.unwrap();
    assert!(
        entries
            .iter()
            .all(|e| e.state == PresenceState::Online && e.game.is_none())
    );
    // ...and it does not hide a public run elsewhere.
    let public = playing("c", "macos", "x:2", 10);
    let merged = merge_presence(&own, &[secret, public], visibility, NOW);
    assert_eq!(merged.game, Some(game("x:2")));
}

#[test]
fn visibility_decides_the_devices_and_they_carry_no_id() {
    let own = device("a-secret-id", "windows");
    let other = playing("b-secret-id", "linux", "x:1", 5);
    let others = [other];
    let hidden = merge_presence(&own, &others, DeviceVisibility::Hidden, NOW);
    assert_eq!(hidden.devices, None);
    let typed = merge_presence(&own, &others, DeviceVisibility::Type, NOW)
        .devices
        .unwrap();
    assert_eq!(typed.len(), 2);
    assert!(typed.iter().all(|e| e.name.is_none()));
    assert_eq!(typed[0].device_type.as_deref(), Some("windows"));
    assert_eq!(typed[1].state, PresenceState::InGame);
    let named = merge_presence(&own, &others, DeviceVisibility::Name, NOW)
        .devices
        .unwrap();
    assert_eq!(named[0].name.as_deref(), Some("a-secret-id-name"));
    let payload = merge_presence(&own, &others, DeviceVisibility::Name, NOW)
        .into_payload(Hlc::new(1, 0), NOW);
    let text = serde_json::to_string(&payload).unwrap();
    assert!(!text.contains("deviceId") && !text.contains("b-secret-id\""));
    assert_eq!(payload.last_seen_ms, NOW);
    let hidden = serde_json::to_string(
        &merge_presence(&own, &others, DeviceVisibility::Hidden, NOW)
            .into_payload(Hlc::new(1, 0), NOW),
    )
    .unwrap();
    assert!(!hidden.contains("devices"));
}

#[test]
fn an_entry_older_than_20_minutes_is_ignored() {
    let own = device("a", "windows");
    let mut stale = playing("b", "linux", "x:1", 5);
    stale.issued_at_ms = NOW - OWN_PRESENCE_TTL_MS;
    let merged = merge_presence(&own, &[stale.clone()], DeviceVisibility::Type, NOW);
    assert_eq!(merged.state, PresenceState::InGame);
    stale.issued_at_ms = NOW - OWN_PRESENCE_TTL_MS - 1;
    let merged = merge_presence(&own, &[stale], DeviceVisibility::Type, NOW);
    assert_eq!(merged.state, PresenceState::Online);
    assert_eq!(merged.devices.unwrap().len(), 1);
}

#[test]
fn more_than_32_devices_are_truncated_and_a_device_counts_once() {
    let own = device("dev-00", "windows");
    let mut others: Vec<_> = (1..40)
        .map(|i| device(&format!("dev-{i:02}"), "linux"))
        .collect();
    others.push(device("dev-00", "linux"));
    let merged = merge_presence(&own, &others, DeviceVisibility::Type, NOW);
    assert_eq!(merged.devices.unwrap().len(), MAX_PRESENCE_DEVICES);
}

fn payload() -> PresencePayload {
    merge_presence(&device("a", "windows"), &[], DeviceVisibility::Type, NOW)
        .into_payload(Hlc::new(7, 2), NOW)
}

#[test]
fn a_payload_round_trips_and_is_checked() {
    let p = payload();
    let bytes = p.to_payload().unwrap();
    assert_eq!(PresencePayload::from_payload(&bytes).unwrap(), p);
    let json = serde_json::to_value(&p).unwrap();
    assert_eq!(json["state"], "online");
    assert_eq!(json["devices"][0]["type"], "windows");
    assert!(json.get("game").is_none());

    let mut many = p.clone();
    many.devices = Some(vec![p.devices.clone().unwrap()[0].clone(); 33]);
    assert_eq!(many.check(), Err(DocumentFormatError::at("/devices")));
    let mut long = p.clone();
    long.devices.as_mut().unwrap()[0].name = Some("n".repeat(129));
    assert_eq!(
        long.check(),
        Err(DocumentFormatError::at("/devices/0/name"))
    );
    let mut game_bad = p;
    game_bad.game = Some(GameRef {
        canonical_id: String::new(),
        name: "x".into(),
    });
    assert_eq!(game_bad.check(), Err(DocumentFormatError::at("/game")));
    let text = br#"{"version":"0000000000000001-000000","issuedAtMs":1,"state":"online","lastSeenMs":1,"extra":1}"#;
    assert!(PresencePayload::from_payload(text).is_ok());
}
