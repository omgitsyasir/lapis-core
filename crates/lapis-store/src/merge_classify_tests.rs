use lapis_domain::{Hlc, OpChange, OpKind, SyncOp};
use serde_json::{Value, json};

use super::*;
use crate::Store;
use crate::test_support::remote_op;

const G: &str = "8a1c3f4e-0000-4000-8000-000000000001";

fn op(device: &str, kind: &str, entity: &str, field: &str, value: Value) -> SyncOp {
    let json = remote_op(
        device,
        Hlc::new(5, 0),
        kind,
        entity,
        field,
        OpChange::Set(value),
    );
    serde_json::from_value(json).unwrap()
}

fn class(device: &str, kind: &str, entity: &str, field: &str, value: Value) -> Class {
    classify(&op(device, kind, entity, field, value))
}

fn invalid(class: Class) -> bool {
    matches!(class, Class::Invalid(_))
}

#[test]
fn newer_schema_and_unknown_kinds_are_deferred() {
    let mut newer = op("b", "game", G, "", json!({}));
    newer.schema = 2;
    assert_eq!(classify(&newer), Class::Deferred("newerSchema"));
    let unknown = op("b", "hologram", G, "", json!({}));
    assert_eq!(classify(&unknown), Class::Deferred("unknownKind"));
}

#[test]
fn a_field_the_kind_does_not_allow_is_invalid() {
    assert!(invalid(class("b", "game", G, "/nope", json!(1))));
    assert!(invalid(class(
        "b",
        "playtime",
        &format!("{G}/b"),
        "/seconds",
        json!({})
    )));
    assert_eq!(
        class("b", "game", G, "/title", json!("T")),
        Class::Apply(OpKind::Game)
    );
}

#[test]
fn only_the_named_device_writes_its_playtime_progress_sessions_and_heads() {
    let total = json!({"seconds": 5, "sessions": 1, "firstPlayed": null, "lastPlayed": null});
    assert_eq!(
        class("b", "playtime", &format!("{G}/b"), "", total.clone()),
        Class::Apply(OpKind::Playtime)
    );
    assert!(invalid(class(
        "c",
        "playtime",
        &format!("{G}/b"),
        "",
        total
    )));

    let progress = json!({"unlockedAt": null, "current": 1, "max": 2});
    let entity = format!("{G}/ACH");
    assert_eq!(
        class("b", "achievement", &entity, "/devices/b", progress.clone()),
        Class::Apply(OpKind::Achievement)
    );
    assert!(invalid(class(
        "c",
        "achievement",
        &entity,
        "/devices/b",
        progress
    )));

    let head = json!({ "node": "a".repeat(64) });
    assert_eq!(
        class("b", "saveHead", &format!("{G}/b"), "", head.clone()),
        Class::Apply(OpKind::SaveHead)
    );
    assert!(invalid(class("c", "saveHead", &format!("{G}/b"), "", head)));
    assert!(invalid(class(
        "b",
        "saveHead",
        &format!("{G}/b"),
        "",
        json!({"node": "xyz"})
    )));
}

#[test]
fn a_save_node_whose_id_is_not_its_hash_is_invalid() {
    let value = json!({
        "gameId": G, "parents": [], "manifest": "b".repeat(64), "deviceId": "b",
        "savedAt": "2026-01-01T00:00:00Z", "playtimeSeconds": 0,
    });
    let right = lapis_domain::save_node_id(&G.parse().unwrap(), &"b".repeat(64), &[]);
    assert_eq!(
        class("b", "saveNode", &right, "", value.clone()),
        Class::Apply(OpKind::SaveNode)
    );
    assert!(invalid(class("b", "saveNode", &"c".repeat(64), "", value)));
}

#[test]
fn aliases_sessions_devices_and_profiles_are_shaped() {
    assert_eq!(
        class("b", "alias", G, "", json!({"into": G})),
        Class::Apply(OpKind::Alias)
    );
    assert!(invalid(class("b", "alias", G, "", json!({"into": null}))));
    assert!(invalid(class("b", "alias", "nope", "", json!({"into": G}))));
    assert_eq!(
        class("b", "device", "b", "", json!({"name": "pc"})),
        Class::Apply(OpKind::Device)
    );
    assert!(invalid(class(
        "c",
        "device",
        "b",
        "",
        json!({"name": "pc"})
    )));

    let profile = json!({"gameId": G, "name": "n", "target": {"type": "default"},
        "files": [{"livePath": "a"}]});
    let entity = "9e2a0000-0000-4000-8000-000000000001";
    assert_eq!(
        class("b", "configProfile", entity, "", profile),
        Class::Apply(OpKind::ConfigProfile)
    );
    let bad = json!({"gameId": G, "name": "n", "target": {"type": "default"},
        "files": [{"livePath": "a", "blob": "zz"}]});
    assert!(invalid(class("b", "configProfile", entity, "", bad)));
}

#[test]
fn an_op_that_is_never_applied_stays_unapplied_and_reports_why() {
    let store = Store::open_in_memory().unwrap();
    let mut newer = op("b", "game", G, "", json!({}));
    newer.schema = 2;
    let ops = [
        serde_json::to_value(newer).unwrap(),
        remote_op(
            "b",
            Hlc::new(6, 0),
            "hologram",
            G,
            "",
            OpChange::Set(json!({})),
        ),
        remote_op(
            "b",
            Hlc::new(7, 0),
            "game",
            G,
            "/nope",
            OpChange::Set(json!(1)),
        ),
    ];

    let (_, report) = store.receive_batch(&ops).unwrap();
    assert_eq!(
        (report.applied, report.deferred, report.invalid.len()),
        (0, 2, 1)
    );
    let again = store.apply_pending().unwrap();
    assert_eq!(
        (again.applied, again.deferred, again.invalid.len()),
        (0, 2, 1)
    );

    let applied = |text: &str| -> i64 {
        store
            .lock()
            .query_row(
                &format!("SELECT count(*) FROM sync_ops WHERE {text}"),
                [],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(applied("applied = 1"), 0);
    assert_eq!(applied("applied = 0"), 3);
}

#[test]
fn settings_ops_classified() {
    let game = format!("{G}/example-presence");
    let ok = |kind: &str, entity: &str, field: &str| {
        class("b", kind, entity, field, json!(null)) == Class::Apply(OpKind::parse(kind).unwrap())
    };
    assert!(ok("gameExtensionSettings", &game, "/line1"));
    assert!(ok("gameExtensionSettings", &game, "/a~1b"));
    assert!(ok("extensionConfig", "example-presence", "/browsing"));
    assert!(ok("hostSettings", "desktop", "/theme"));
    assert_eq!(
        game_of(&op("b", "gameExtensionSettings", &game, "/k", json!(1))),
        uuid::Uuid::parse_str(G).ok()
    );
    assert_eq!(
        game_of(&op("b", "hostSettings", "desktop", "/k", json!(1))),
        None
    );

    for (kind, entity, field) in [
        ("hostSettings", "Bad Host", "/k"),
        ("hostSettings", "desktop", ""),
        ("hostSettings", "desktop", "/"),
        ("hostSettings", "desktop", "/a/b"),
        ("extensionConfig", "Example-Presence", "/k"),
        ("extensionConfig", "a/b", "/k"),
        ("gameExtensionSettings", "not-a-uuid/example-presence", "/k"),
        ("gameExtensionSettings", G, "/k"),
        ("gameExtensionSettings", &format!("{G}/Example"), "/k"),
    ] {
        assert!(
            invalid(class("b", kind, entity, field, json!(1))),
            "{kind} {entity} {field}"
        );
    }
    let mut tombstone = op("b", "hostSettings", "desktop", "/k", json!(1));
    tombstone.value = None;
    tombstone.tombstone = Some(true);
    assert_eq!(classify(&tombstone), Class::Apply(OpKind::HostSettings));
}

#[test]
fn every_signed_kind_refuses_tombstones() {
    let signed: Vec<OpKind> = OpKind::ALL.into_iter().filter(|k| k.is_signed()).collect();
    assert_eq!(
        signed,
        vec![
            OpKind::UserKey,
            OpKind::DeviceCertificate,
            OpKind::DeviceRevocation,
            OpKind::Profile,
            OpKind::IdentitySettings,
            OpKind::KeyRotation
        ]
    );
    for kind in signed {
        let mut tombstone = op("b", kind.as_str(), "e", "", json!(1));
        tombstone.value = None;
        tombstone.tombstone = Some(true);
        assert!(invalid(classify(&tombstone)), "{}", kind.as_str());
        // The same op as a set is fine.
        assert_eq!(
            class("b", kind.as_str(), "e", "", json!(1)),
            Class::Apply(kind)
        );
        // And a local write of a tombstone is refused.
        let store = Store::open_in_memory().unwrap();
        assert!(
            store
                .write_identity_op(kind, "e", OpChange::Tombstone)
                .is_err()
        );
    }
    // The mailbox kinds are tombstoned when a request ends.
    let mut gone = op("b", "joinGrant", "e", "", json!(1));
    gone.value = None;
    gone.tombstone = Some(true);
    assert_eq!(classify(&gone), Class::Apply(OpKind::JoinGrant));
}

#[test]
fn a_tombstone_for_a_revocation_is_refused_by_merge() {
    let store = Store::open_in_memory().unwrap();
    let good = remote_op(
        "b",
        Hlc::new(5, 0),
        "deviceRevocation",
        "rev/1",
        "",
        OpChange::Set(json!({"sig": "x"})),
    );
    let later = remote_op(
        "b",
        Hlc::new(9, 0),
        "deviceRevocation",
        "rev/1",
        "",
        OpChange::Tombstone,
    );
    let (_, report) = store.receive_batch(&[good, later]).unwrap();
    assert_eq!((report.applied, report.invalid.len()), (1, 1));
    let rows = store.identity_ops(OpKind::DeviceRevocation).unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].value.is_some());
}
