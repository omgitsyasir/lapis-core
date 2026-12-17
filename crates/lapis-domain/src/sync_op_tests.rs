use serde_json::json;

use super::*;

fn op() -> SyncOp {
    SyncOp::local(
        "dev",
        Hlc::new(1_797_328_800_000, 3),
        OpKind::Game,
        "g1",
        "/user/favorite",
        OpChange::Set(json!(true)),
    )
}

#[test]
fn local_builds_the_op_id_and_serializes_camel_case() {
    let op = op();
    assert_eq!(op.op_id, "dev/0001797328800000-000003");
    let json = serde_json::to_value(&op).unwrap();
    assert_eq!(json["opId"], "dev/0001797328800000-000003");
    assert_eq!(json["deviceId"], "dev");
    assert_eq!(json["hlc"], "0001797328800000-000003");
    assert_eq!(json["kind"], "game");
    assert!(json.get("tombstone").is_none());
    op.check().unwrap();
}

#[test]
fn unknown_fields_and_null_values_round_trip() {
    let text = r#"{"opId":"d/0000000000000001-000000","schema":2,"hlc":"0000000000000001-000000",
        "deviceId":"d","kind":"future","entity":"e","field":"","value":null,"extra":{"a":1}}"#;
    let op: SyncOp = serde_json::from_str(text).unwrap();
    assert_eq!(op.value, Some(serde_json::Value::Null));
    assert_eq!(op.extra["extra"], json!({"a": 1}));
    let again: SyncOp = serde_json::from_str(&serde_json::to_string(&op).unwrap()).unwrap();
    assert_eq!(again, op);
    op.check().unwrap();
}

#[test]
fn a_tombstone_has_no_value() {
    let op = SyncOp::local(
        "d",
        Hlc::new(1, 0),
        OpKind::Game,
        "g",
        "",
        OpChange::Tombstone,
    );
    let json = serde_json::to_value(&op).unwrap();
    assert!(json.get("value").is_none());
    assert_eq!(json["tombstone"], true);
    op.check().unwrap();
}

#[test]
fn check_rejects_malformed_ops() {
    let mut bad = op();
    bad.op_id = "other/0001797328800000-000003".into();
    assert!(matches!(bad.check(), Err(OpError::Invalid { .. })));

    let mut bad = op();
    bad.entity = "x".repeat(MAX_ENTITY_BYTES + 1);
    assert!(matches!(bad.check(), Err(OpError::Invalid { .. })));
    bad.entity.clear();
    assert!(matches!(bad.check(), Err(OpError::Invalid { .. })));

    let mut bad = op();
    bad.tombstone = Some(true);
    assert!(matches!(bad.check(), Err(OpError::Invalid { .. })));

    let mut bad = op();
    bad.value = None;
    assert!(matches!(bad.check(), Err(OpError::Invalid { .. })));

    let mut bad = op();
    bad.field = "title".into();
    assert!(matches!(bad.check(), Err(OpError::Invalid { .. })));

    let mut bad = op();
    bad.device_id.clear();
    assert!(matches!(bad.check(), Err(OpError::Invalid { .. })));
}

#[test]
fn check_rejects_an_op_over_256_kib() {
    let mut big = op();
    big.value = Some(json!("x".repeat(MAX_OP_BYTES)));
    assert!(matches!(big.check(), Err(OpError::TooLarge { .. })));
}

#[test]
fn entity_helpers() {
    assert_eq!(playtime_entity("g", "d"), "g/d");
    assert_eq!(achievement_entity("g", "ACH"), "g/ACH");
    assert_eq!(achievement_field("d"), "/devices/d");
    assert_eq!(
        OpKind::AchievementDefinitions.as_str(),
        "achievementDefinitions"
    );
}

#[test]
fn kinds_parse_back_and_unknown_ones_do_not() {
    for kind in OpKind::ALL {
        assert_eq!(OpKind::parse(kind.as_str()), Some(kind));
    }
    assert_eq!(OpKind::parse("hologram"), None);
}

#[test]
fn order_is_clock_then_device() {
    let mut a = op();
    let mut b = op();
    a.device_id = "a".into();
    b.device_id = "b".into();
    assert!(a.order() < b.order());
    b.hlc = Hlc::new(1, 0);
    assert!(a.order() > b.order());
}

#[test]
fn fields_are_allowed_per_kind() {
    assert!(op_field_allowed(OpKind::Game, ""));
    assert!(op_field_allowed(OpKind::Game, "/title"));
    assert!(op_field_allowed(OpKind::Game, "/user/favorite"));
    assert!(!op_field_allowed(OpKind::Game, "/user/"));
    assert!(!op_field_allowed(OpKind::Game, "/user/a/b"));
    assert!(!op_field_allowed(OpKind::Game, "/configProfiles"));
    assert!(!op_field_allowed(OpKind::Game, "/nope"));
    assert!(op_field_allowed(OpKind::Achievement, "/devices/pc"));
    assert!(!op_field_allowed(OpKind::Achievement, ""));
    assert!(!op_field_allowed(OpKind::Achievement, "/devices/"));
    assert!(op_field_allowed(OpKind::Playtime, ""));
    assert!(!op_field_allowed(OpKind::Playtime, "/seconds"));
}

#[test]
fn settings_kinds_round_trip_and_fields() {
    assert_eq!(OpKind::ALL.len(), 26);
    assert_eq!(OpKind::SIGNED_KINDS.len(), 9);
    for kind in [OpKind::FriendToken, OpKind::Invite, OpKind::RevokedTokens] {
        assert!(kind.is_signed(), "{}", kind.as_str());
    }
    assert!(!OpKind::Friend.is_signed());
    for kind in [
        OpKind::Profile,
        OpKind::IdentitySettings,
        OpKind::KeyRotation,
    ] {
        assert!(OpKind::ALL.contains(&kind));
        assert!(OpKind::SIGNED_KINDS.contains(&kind));
        assert!(kind.is_signed());
        assert_eq!(OpKind::parse(kind.as_str()), Some(kind));
    }
    assert_eq!(OpKind::Profile.as_str(), "profile");
    assert_eq!(OpKind::IdentitySettings.as_str(), "identitySettings");
    assert_eq!(OpKind::KeyRotation.as_str(), "keyRotation");
    for (kind, name) in [
        (OpKind::GameExtensionSettings, "gameExtensionSettings"),
        (OpKind::ExtensionConfig, "extensionConfig"),
        (OpKind::HostSettings, "hostSettings"),
    ] {
        assert_eq!(kind.as_str(), name);
        assert_eq!(OpKind::parse(name), Some(kind));
        assert!(op_field_allowed(kind, "/key"));
        assert!(op_field_allowed(kind, "/a~1b"));
        assert!(!op_field_allowed(kind, ""));
        assert!(!op_field_allowed(kind, "/"));
        assert!(!op_field_allowed(kind, "/a/b"));
    }
}

#[test]
fn identity_kinds_parse_and_take_only_the_entity() {
    for name in [
        "userKey",
        "deviceCertificate",
        "deviceRevocation",
        "joinRequest",
        "joinGrant",
    ] {
        let kind = OpKind::parse(name).unwrap();
        assert_eq!(kind.as_str(), name);
        assert!(op_field_allowed(kind, ""));
        assert!(!op_field_allowed(kind, "/x"));
    }
}
