use std::fs;
use std::sync::Arc;

use lapis_domain::GameState;
use lapis_extensions::MANIFEST_NAME;
use serde_json::{Value, json};

use crate::test_sidecar::{FakeSidecars, ID, VERSION, install_depot};
use crate::test_support::{Bed, until};
use crate::{EngineEvent, LapisEngine};

const SECRET: &str = "hunter2-very-secret";

fn schema() -> Value {
    json!({"type": "object", "required": ["host"], "properties": {
        "host": {"type": "string", "minLength": 1},
        "port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": 8080},
        "token": {"type": "string", "format": "secret"}
    }})
}

/// The depot package, declaring `schema` when given.
fn install(bed: &Bed, schema: Option<Value>) {
    install_depot(bed);
    let Some(schema) = schema else { return };
    let path = bed.path(&format!("data/extensions/{ID}/{VERSION}/{MANIFEST_NAME}"));
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["schemaVersion"] = json!(2);
    manifest["configSchema"] = schema;
    fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
}

async fn open(bed: &Bed, sidecars: &Arc<FakeSidecars>) -> LapisEngine {
    let mut config = bed.config();
    config.sidecar_runner = sidecars.clone();
    LapisEngine::open(config).await.unwrap().0
}

fn changed(event: &EngineEvent) -> bool {
    matches!(event, EngineEvent::ExtensionConfigChanged { .. })
}

#[tokio::test]
async fn a_config_round_trips_with_defaults_and_is_announced_once() {
    let bed = Bed::new();
    install(&bed, Some(schema()));
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();

    let empty = engine.extension_config("depot").await.unwrap();
    assert_eq!(empty.schema, Some(schema()));
    assert_eq!(empty.value, json!({"port": 8080}));

    let refused = engine
        .set_extension_config(ID, json!({"host": "nas", "port": 70000}))
        .await
        .unwrap_err();
    assert_eq!(refused.code, "extension.invalidConfig");
    assert!(refused.message.contains("/port"), "{}", refused.message);
    let after = engine.extension_config(ID).await.unwrap();
    assert_eq!(after.value, json!({"port": 8080}), "nothing was stored");

    engine
        .set_extension_config("DEPOT", json!({"host": "nas"}))
        .await
        .unwrap();
    let seen = until(&mut events, changed).await;
    assert_eq!(seen.iter().filter(|e| changed(e)).count(), 1);
    assert_eq!(
        seen.last(),
        Some(&EngineEvent::ExtensionConfigChanged { id: ID.into() })
    );
    let read = engine.extension_config(ID).await.unwrap();
    assert_eq!(read.value, json!({"host": "nas", "port": 8080}));
    let json = serde_json::to_value(&read).unwrap();
    assert_eq!(json["schema"], schema());
    engine.shutdown().await;
}

#[tokio::test]
async fn without_a_schema_or_an_extension_there_is_no_config() {
    let bed = Bed::new();
    install(&bed, None);
    let (engine, _) = bed.open().await;
    let config = engine.extension_config(ID).await.unwrap();
    assert_eq!(config.value, json!({}));
    let json = serde_json::to_value(&config).unwrap();
    assert_eq!(
        json,
        json!({"schema": null, "value": {}, "secretsSet": [], "secretStoreAvailable": true})
    );

    let none = engine
        .set_extension_config(ID, json!({}))
        .await
        .unwrap_err();
    assert_eq!(none.code, "extension.noConfig");
    let unknown = engine.extension_config("nope").await.unwrap_err();
    assert_eq!(unknown.code, "extension.notFound");
    let unknown = engine.set_extension_config("nope", json!({})).await;
    assert_eq!(unknown.unwrap_err().code, "extension.notFound");
    engine.shutdown().await;
}

#[tokio::test]
async fn a_secret_reaches_neither_the_records_nor_the_config_file() {
    let bed = Bed::new();
    install(&bed, Some(schema()));
    let sidecars = Arc::new(FakeSidecars::default());
    let engine = open(&bed, &sidecars).await;
    engine.set_enabled(ID, true).await.unwrap();
    let mut events = engine.subscribe();
    let given = json!({"host": "nas", "token": SECRET});
    engine.set_extension_config(ID, given).await.unwrap();

    engine.enqueue(bed.transfer(1, "depot")).await.unwrap();
    until(&mut events, |e| {
        matches!(
            e,
            EngineEvent::GameStateChanged {
                state: Some(GameState::Installed),
                ..
            }
        )
    })
    .await;
    engine.shutdown().await;

    let file = bed.path("data/extension-data/depot/.lapis/extension-config.json");
    let text = fs::read_to_string(&file).unwrap();
    assert!(!text.contains(SECRET) && !text.contains("token"), "{text}");
    let written: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(written, json!({"host": "nas", "port": 8080}));
    assert!(fs::metadata(&file).unwrap().permissions().readonly());

    let stored = bed.store().extension_config(ID).unwrap().unwrap();
    assert_eq!(stored, json!({"host": "nas"}));
    let raw = fs::read(bed.path("data/records.db")).unwrap();
    let needle = SECRET.as_bytes();
    assert!(!raw.windows(needle.len()).any(|w| w == needle));
}

#[tokio::test]
async fn invalid_config_data_paths() {
    let bed = Bed::new();
    install(&bed, Some(schema()));
    let (engine, _) = bed.open().await;
    let refused = engine
        .set_extension_config(ID, json!({"port": 70000}))
        .await
        .unwrap_err();
    assert_eq!(refused.code, "extension.invalidConfig");
    let data = refused.data.unwrap();
    assert_eq!(data["paths"], json!(["/host", "/port"]));
    engine.shutdown().await;
}
