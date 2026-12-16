use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::EngineEvent;
use crate::game_settings::tests::{drain, map};
use crate::test_support::Bed;

fn changes(items: &[(&str, Option<Value>)]) -> BTreeMap<String, Option<Value>> {
    items
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect()
}

fn is_host_event(event: &EngineEvent) -> bool {
    matches!(event, EngineEvent::HostSettingsChanged { .. })
}

#[tokio::test]
async fn round_trip_and_event() {
    let (engine, _) = Bed::new().open().await;
    let mut events = engine.subscribe();
    assert!(engine.host_settings("desktop").await.unwrap().is_empty());

    let set = changes(&[("theme", Some(json!("dark"))), ("note", Some(Value::Null))]);
    let got = engine
        .set_host_settings("desktop", set.clone())
        .await
        .unwrap();
    assert_eq!(got, map(json!({"theme": "dark", "note": null})));
    let seen = drain(&mut events, is_host_event);
    assert_eq!(
        seen,
        [EngineEvent::HostSettingsChanged {
            host: "desktop".into()
        }]
    );
    assert_eq!(
        serde_json::to_value(&seen[0]).unwrap()["host"],
        json!("desktop")
    );

    // The same values again, and removing a key that is not there: nothing changes.
    let same = engine.set_host_settings("desktop", set).await.unwrap();
    assert_eq!(same, got);
    let none = changes(&[("absent", None)]);
    engine.set_host_settings("desktop", none).await.unwrap();
    assert!(drain(&mut events, is_host_event).is_empty());

    let removed = changes(&[("theme", None)]);
    let after = engine.set_host_settings("desktop", removed).await.unwrap();
    assert_eq!(after, map(json!({"note": null})));
    assert_eq!(engine.host_settings("desktop").await.unwrap(), after);
    assert_eq!(drain(&mut events, is_host_event).len(), 1);
    // Another host has its own settings.
    assert!(
        engine
            .host_settings("tv.living-room")
            .await
            .unwrap()
            .is_empty()
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn limits() {
    let (engine, _) = Bed::new().open().await;
    let mut events = engine.subscribe();

    let bad = engine.host_settings("Bad Host").await.unwrap_err();
    assert_eq!(bad.code, "settings.invalid");
    assert_eq!(bad.data.unwrap()["paths"], json!(["/host"]));
    let bad = engine
        .set_host_settings("Bad Host", changes(&[("a", Some(json!(1)))]))
        .await
        .unwrap_err();
    assert_eq!(
        (bad.code, bad.data.unwrap()["paths"].clone()),
        ("settings.invalid", json!(["/host"]))
    );

    let key = engine
        .set_host_settings("desktop", changes(&[("a\nb", Some(json!(1)))]))
        .await
        .unwrap_err();
    assert_eq!(key.code, "settings.invalid");
    assert_eq!(key.data.unwrap()["paths"], json!(["/a\nb"]));
    let empty = engine
        .set_host_settings("desktop", changes(&[("", Some(json!(1)))]))
        .await
        .unwrap_err();
    assert_eq!(empty.code, "settings.invalid");

    let big = "x".repeat(16 * 1024);
    let large = engine
        .set_host_settings("desktop", changes(&[("big", Some(json!(big)))]))
        .await
        .unwrap_err();
    assert_eq!(large.code, "settings.tooLarge");
    assert_eq!(large.data.unwrap()["paths"], json!(["/big"]));

    let many: Vec<(String, Option<Value>)> = (0..257)
        .map(|n| (format!("k{n:03}"), Some(json!(n))))
        .collect();
    let many: BTreeMap<_, _> = many.into_iter().collect();
    let large = engine.set_host_settings("desktop", many).await.unwrap_err();
    assert_eq!(large.code, "settings.tooLarge");
    assert_eq!(large.data.unwrap()["paths"], json!(["/"]));

    assert!(engine.host_settings("desktop").await.unwrap().is_empty());
    assert!(drain(&mut events, is_host_event).is_empty());
    engine.shutdown().await;
}
