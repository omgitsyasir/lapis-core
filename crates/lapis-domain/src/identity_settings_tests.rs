use super::*;

#[test]
fn the_defaults_are_type_and_relay_on() {
    let settings = IdentitySettings::default();
    assert_eq!(settings.device_visibility, DeviceVisibility::Type);
    assert_eq!(
        settings.relay,
        RelaySettings {
            profile: true,
            stats: true
        }
    );
    assert_eq!(
        serde_json::to_value(settings).unwrap(),
        serde_json::json!({"deviceVisibility": "type", "relay": {"profile": true, "stats": true}})
    );
}

#[test]
fn an_input_changes_only_what_it_names() {
    let current = IdentitySettings::default();
    let input = IdentitySettingsInput {
        device_visibility: Some(DeviceVisibility::Hidden),
        relay: None,
    };
    let changed = input.apply(&current);
    assert_eq!(changed.device_visibility, DeviceVisibility::Hidden);
    assert_eq!(changed.relay, current.relay);
    assert_eq!(IdentitySettingsInput::default().apply(&changed), changed);
    let relay = RelaySettings {
        profile: false,
        stats: true,
    };
    let input = IdentitySettingsInput {
        device_visibility: None,
        relay: Some(relay),
    };
    assert_eq!(input.apply(&changed).relay, relay);
}

#[test]
fn visibility_has_three_lower_case_names() {
    for (visibility, name) in [
        (DeviceVisibility::Type, "type"),
        (DeviceVisibility::Name, "name"),
        (DeviceVisibility::Hidden, "hidden"),
    ] {
        assert_eq!(serde_json::to_value(visibility).unwrap(), name);
        let back: DeviceVisibility = serde_json::from_value(name.into()).unwrap();
        assert_eq!(back, visibility);
    }
    assert!(serde_json::from_value::<DeviceVisibility>("Hidden".into()).is_err());
}

#[test]
fn a_payload_round_trips_and_drops_unknown_members() {
    let settings = IdentitySettings {
        device_visibility: DeviceVisibility::Name,
        relay: RelaySettings {
            profile: true,
            stats: false,
        },
    };
    let payload = IdentitySettingsPayload::new(Hlc::new(5, 1), 99, &settings);
    let bytes = payload.to_payload().unwrap();
    let back = IdentitySettingsPayload::from_payload(&bytes).unwrap();
    assert_eq!(back, payload);
    assert_eq!(back.settings(), settings);
    assert_eq!(back.meta().issued_at_ms, 99);
    let extra = br#"{"version":"0000000000000005-000001","issuedAtMs":1,"deviceVisibility":"type","relay":{"profile":true,"stats":true},"future":1}"#;
    let parsed = IdentitySettingsPayload::from_payload(extra).unwrap();
    let again = String::from_utf8(parsed.to_payload().unwrap()).unwrap();
    assert!(!again.contains("future"));
    assert!(IdentitySettingsPayload::from_payload(b"{}").is_err());
    let bad = br#"{"version":"x","issuedAtMs":1,"deviceVisibility":"type","relay":{"profile":true,"stats":true}}"#;
    assert_eq!(
        IdentitySettingsPayload::from_payload(bad),
        Err(DocumentFormatError::at("/version"))
    );
}
