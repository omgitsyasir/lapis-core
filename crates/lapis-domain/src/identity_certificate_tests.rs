use super::*;

fn id(kind: &str, id: &str) -> TransportId {
    TransportId {
        kind: kind.into(),
        id: id.into(),
    }
}

fn user() -> UserId {
    UserId::from_public_key(&[7u8; 32])
}

#[test]
fn nine_ids_a_bad_kind_and_a_long_id_are_each_refused() {
    let nine: Vec<TransportId> = (0..9).map(|i| id("providera", &format!("id{i}"))).collect();
    assert!(check_transport_ids(&nine).is_err());
    assert!(check_transport_ids(&nine[..8]).is_ok());
    for kind in ["", "Provider", "1abc", "a_b", "a b", &"a".repeat(33)] {
        assert!(check_transport_ids(&[id(kind, "x")]).is_err(), "{kind:?}");
    }
    assert!(check_transport_ids(&[id("a.b-c9", "x")]).is_ok());
    assert!(check_transport_ids(&[id("a", &"x".repeat(129))]).is_err());
    assert!(check_transport_ids(&[id("a", &"x".repeat(128))]).is_ok());
    assert!(check_transport_ids(&[id("a", "")]).is_err());
}

#[test]
fn duplicates_are_removed_and_the_ids_sorted() {
    let got =
        check_transport_ids(&[id("b", "2"), id("a", "z"), id("b", "2"), id("a", "y")]).unwrap();
    assert_eq!(got, vec![id("a", "y"), id("a", "z"), id("b", "2")]);
}

#[test]
fn a_certificate_has_no_name_and_round_trips_through_its_payload() {
    let cert = DeviceCertificate {
        user_id: user(),
        device_id: "dev-1".into(),
        transport_ids: vec![id("providera", "x")],
        issued_at_ms: 5,
        serial: "00ff00ff00ff00ff".into(),
    };
    let bytes = cert.to_payload().unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let mut keys: Vec<&String> = json.as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(
        keys,
        ["deviceId", "issuedAtMs", "serial", "transportIds", "userId"]
    );
    assert_eq!(DeviceCertificate::from_payload(&bytes).unwrap(), cert);
}

#[test]
fn a_certificate_with_a_bad_serial_or_id_is_refused() {
    let mut cert = DeviceCertificate {
        user_id: user(),
        device_id: "d".into(),
        transport_ids: vec![],
        issued_at_ms: 1,
        serial: "ABCDEF0123456789".into(),
    };
    assert!(cert.check().is_err());
    cert.serial = "abcdef012345678".into();
    assert!(cert.check().is_err());
    cert.serial = "abcdef0123456789".into();
    cert.check().unwrap();
    cert.device_id = String::new();
    assert!(cert.check().is_err());
}

#[test]
fn the_user_key_record_checks_that_the_user_id_is_the_hash() {
    let key = [9u8; 32];
    let mut record = UserKeyRecord {
        user_id: UserId::from_public_key(&key),
        public_key: crate::base64url_encode(&key),
        created_at_ms: 1,
    };
    assert_eq!(record.checked_public_key().unwrap(), key);
    record.user_id = user();
    assert!(record.checked_public_key().is_err());
}

#[test]
fn entities_join_the_parts_with_a_slash() {
    assert_eq!(certificate_entity(&user(), "d1"), format!("{}/d1", user()));
    assert_eq!(
        revocation_entity(&user(), "0123456789abcdef"),
        format!("{}/0123456789abcdef", user())
    );
}
