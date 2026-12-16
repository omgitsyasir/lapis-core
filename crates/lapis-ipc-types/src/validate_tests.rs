//! The stateless checks, one params type at a time.

use std::collections::BTreeMap;

use serde_json::{Number, Value, json};

use crate::*;

fn checked<T: serde::de::DeserializeOwned + Validate>(params: Value) -> Result<T, String> {
    let mut typed: T = serde_json::from_value(params).map_err(|e| e.to_string())?;
    typed.validate().map_err(|e| e.to_string())?;
    Ok(typed)
}

#[test]
fn platforms_are_lowered_and_bounded() {
    let flush = checked::<PlatformParams>(json!({"platform": "GOG-2", "more": 1})).unwrap();
    assert_eq!(flush.platform, "gog-2");
    for bad in [
        json!(""),
        json!("a_b"),
        json!("é"),
        json!("a".repeat(33)),
        json!(1),
        json!(null),
    ] {
        assert!(
            checked::<PlatformParams>(json!({"platform": bad})).is_err(),
            "{bad}"
        );
    }
    assert_eq!(normalize_platform("Steam").as_deref(), Some("steam"));
    assert_eq!(normalize_platform(&"a".repeat(33)), None);
}

#[test]
fn an_app_id_is_short_and_plain() {
    let who = |app_id: Value| {
        checked::<UserIdentityParams>(json!({"platform": "steam", "userId": "u", "appId": app_id}))
    };
    assert_eq!(
        who(json!("app-1_2.3")).unwrap().app_id.as_deref(),
        Some("app-1_2.3")
    );
    assert_eq!(who(json!(null)).unwrap().app_id, None);
    assert!(who(json!("a".repeat(64))).is_ok());
    for bad in [
        json!(""),
        json!("a b"),
        json!("a/b"),
        json!("é"),
        json!("a".repeat(65)),
        json!(7),
    ] {
        assert!(who(bad.clone()).is_err(), "{bad}");
    }
    let long = json!({"platform": "steam", "userId": "u", "displayName": "d".repeat(257)});
    assert!(checked::<UserIdentityParams>(long).is_err());
}

#[test]
fn stats_are_bounded_numbers() {
    let stats =
        |stats: Value| checked::<StatsUpdatedParams>(json!({"platform": "steam", "stats": stats}));
    let entries = |count: usize| -> Value {
        Value::Object((0..count).map(|n| (n.to_string(), json!(n))).collect())
    };
    assert!(stats(entries(MAX_STATS)).is_ok());
    assert!(stats(entries(MAX_STATS + 1)).is_err());
    let name = |len: usize| Value::Object([("n".repeat(len), json!(1))].into_iter().collect());
    assert!(stats(name(MAX_STAT_NAME)).is_ok());
    assert!(stats(name(MAX_STAT_NAME + 1)).is_err());
    assert!(stats(name(0)).is_err());
    for bad in [
        json!({"a": "1"}),
        json!({"a": null}),
        json!({"a": [1]}),
        json!([]),
        json!(null),
    ] {
        assert!(stats(bad.clone()).is_err(), "{bad}");
    }
    let read = stats(json!({"int": 42, "neg": -3, "real": 0.25})).unwrap();
    let want: BTreeMap<String, Number> = [
        ("int".to_owned(), Number::from(42)),
        ("neg".to_owned(), Number::from(-3)),
        ("real".to_owned(), Number::from_f64(0.25).unwrap()),
    ]
    .into();
    assert_eq!(read.stats, want);
    assert!(read.stats["int"].is_u64());
}

#[test]
fn rich_presence_and_labels_are_bounded() {
    let presence = |status: String, fields: Value| {
        checked::<RichPresenceParams>(
            json!({"platform": "steam", "status": status, "fields": fields}),
        )
    };
    let fields = |count: usize, key: usize, value: usize| -> Value {
        let entry = |i| (format!("{i:0key$}"), Value::from("v".repeat(value)));
        Value::Object((0..count).map(entry).collect())
    };
    assert!(presence("s".repeat(256), fields(20, 64, 256)).is_ok());
    assert!(presence(String::new(), json!(null)).is_ok());
    for bad in [
        presence("s".repeat(257), fields(0, 1, 1)),
        presence(String::new(), fields(21, 2, 1)),
        presence(String::new(), fields(1, 65, 1)),
        presence(String::new(), fields(1, 1, 257)),
        presence(String::new(), json!({"a": 1})),
    ] {
        assert!(bad.is_err());
    }
    let label = |len: usize| checked::<TakeSnapshotParams>(json!({"label": "l".repeat(len)}));
    assert!(label(MAX_LABEL).is_ok());
    assert!(label(MAX_LABEL + 1).is_err());
    assert_eq!(
        checked::<TakeSnapshotParams>(json!({})).unwrap().label,
        None
    );
    assert!(checked::<EmptyParams>(json!({"anything": 1})).is_ok());
}

#[test]
fn counts_fit_32_bits_and_a_token_does_not_show() {
    let report = |current: Value| {
        checked::<AchievementUnlockedParams>(
            json!({"platform": "steam", "apiName": "A", "current": current, "max": 2}),
        )
    };
    assert!(report(json!(1)).is_ok());
    for bad in [json!(-1), json!(1.5), json!(4_294_967_296_u64), json!("1")] {
        assert!(report(bad).is_err());
    }
    let hello = checked::<HelloParams>(json!({"token": "very-secret"})).unwrap();
    assert!(!format!("{hello:?}").contains("very-secret"));
    let invalid = Invalid::new("label", "is too long");
    assert_eq!(invalid.to_string(), "'label' is too long");
}

#[test]
fn method_names_are_the_variants_lower_camel_cased() {
    for method in Method::ALL {
        let written = serde_json::to_value(method).unwrap();
        assert_eq!(written, method.as_str());
        assert_eq!(Method::from_name(method.as_str()), Some(method));
    }
    for told in NotificationMethod::ALL {
        assert_eq!(serde_json::to_value(told).unwrap(), told.as_str());
    }
    assert_eq!(Method::from_name("Hello"), None);
}

#[test]
fn optional_members_are_left_out_and_ids_kept_apart_from_null() {
    let result = HelloResult {
        protocol_version: PROTOCOL_VERSION,
        game_id: "g".into(),
        platform: None,
        protocol_minor: None,
    };
    let written = serde_json::to_value(&result).unwrap();
    assert_eq!(written, json!({"protocolVersion": 1, "gameId": "g"}));
    let null_id: Request<Value> =
        serde_json::from_value(json!({"jsonrpc": "2.0", "id": null, "method": "m"})).unwrap();
    assert_eq!(null_id.id, Some(Value::Null));
    let no_id: Request<Value> =
        serde_json::from_value(json!({"jsonrpc": "2.0", "method": "m"})).unwrap();
    assert_eq!(no_id.id, None);
    let refused = Response::<Value>::error(json!(1), ErrorObject::refused(RATE_LIMITED));
    let written = serde_json::to_value(&refused).unwrap();
    let want = json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32000, "message": "ipc.rateLimited", "data": {"code": "ipc.rateLimited"}}});
    assert_eq!(written, want);
}

fn state(state: &str) -> SyncStateChangedNotice {
    SyncStateChangedNotice {
        state: state.to_owned(),
        dataset: Some("saves".to_owned()),
        remote: None,
        code: None,
    }
}

#[test]
fn a_sync_state_notice_names_a_state_a_dataset_and_a_code_only_for_errors() {
    for known in ["syncing", "synced", "error", "offline"] {
        assert!(state(known).validate().is_ok(), "{known}");
    }
    assert!(state("idle").validate().is_err());
    assert!(state("authRequired").validate().is_err());
    let mut wrong = state("synced");
    wrong.dataset = Some("games".to_owned());
    assert_eq!(wrong.validate().unwrap_err().member, "dataset");
    let mut nameless = state("synced");
    nameless.dataset = None;
    assert!(nameless.validate().is_ok());

    let mut remote = state("synced");
    remote.remote = Some("r".repeat(MAX_SYNC_NAME));
    assert!(remote.validate().is_ok());
    remote.remote = Some("r".repeat(MAX_SYNC_NAME + 1));
    assert_eq!(remote.validate().unwrap_err().member, "remote");

    let mut failed = state("error");
    failed.code = Some("remote.auth-required".to_owned());
    assert!(failed.validate().is_ok());
    for bad in ["Remote.Auth", "has space", "", "-lead", &"c".repeat(65)] {
        failed.code = Some(bad.to_owned());
        assert_eq!(failed.validate().unwrap_err().member, "code", "{bad}");
    }
    let mut stray = state("synced");
    stray.code = Some("remote.offline".to_owned());
    assert_eq!(stray.validate().unwrap_err().member, "code");
}

#[test]
fn a_conflict_notice_needs_a_dataset_and_an_id_that_fits() {
    let mut notice = ConflictDetectedNotice {
        dataset: "saves".to_owned(),
        conflict_id: "sc_0f3a".to_owned(),
    };
    assert!(notice.validate().is_ok());
    notice.conflict_id = String::new();
    assert_eq!(notice.validate().unwrap_err().member, "conflictId");
    notice.conflict_id = "c".repeat(MAX_SYNC_NAME + 1);
    assert!(notice.validate().is_err());
    notice.conflict_id = "sc_1".to_owned();
    notice.dataset = "nope".to_owned();
    assert_eq!(notice.validate().unwrap_err().member, "dataset");
}

#[test]
fn the_sync_notices_leave_out_what_is_unknown_and_never_write_null() {
    let written = serde_json::to_value(state("syncing").clone()).unwrap();
    assert_eq!(written, json!({"state": "syncing", "dataset": "saves"}));
}
