use std::fs;

use lapis_domain::GameEntity;
use lapis_extensions::MANIFEST_NAME;
use serde_json::{Map, Value, json};
use tokio::sync::broadcast::Receiver;
use uuid::Uuid;

use crate::test_sidecar::{ID, VERSION, install_depot};
use crate::test_support::Bed;
use crate::{EngineEvent, LapisEngine};

pub(crate) const GAME: Uuid = Uuid::from_u128(0x71);
const SECRET: &str = "hunter2-very-secret";

pub(crate) fn config_schema() -> Value {
    json!({"type": "object", "properties": {
        "browsing": {"type": "string", "default": "off"},
        "theme": {"type": "string"},
        "list": {"type": "array"},
        "token": {"type": "string", "format": "secret"}
    }})
}

pub(crate) fn settings_schema() -> Value {
    json!({"type": "object", "required": ["line1"], "properties": {
        "line1": {"type": "object", "properties": {"template": {"type": "string"}}},
        "buttons": {"type": "array", "items": {"type": "object",
            "properties": {"url": {"type": "string", "minLength": 1}}}},
        "browsing": {"type": "string"},
        "theme": {},
        "list": {"type": "array"}
    }})
}

/// The depot package declaring both schemas (`None`: neither).
pub(crate) fn install_with(bed: &Bed, config: Option<Value>, settings: Option<Value>) {
    install_depot(bed);
    let path = bed.path(&format!("data/extensions/{ID}/{VERSION}/{MANIFEST_NAME}"));
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["schemaVersion"] = json!(2);
    if let Some(config) = config {
        manifest["configSchema"] = config;
    }
    if let Some(settings) = settings {
        manifest["gameSettingsSchema"] = settings;
    }
    fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
}

/// An engine with game [`GAME`] stored and the depot package installed.
pub(crate) async fn open_engine(config: bool, settings: bool) -> (Bed, LapisEngine) {
    let bed = Bed::new();
    bed.seed(71, |game: &mut GameEntity| game.id = GAME);
    install_with(
        &bed,
        config.then(config_schema),
        settings.then(settings_schema),
    );
    let (engine, _) = bed.open().await;
    (bed, engine)
}

pub(crate) fn map(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// The events waiting in `events` that `keep` accepts.
pub(crate) fn drain(
    events: &mut Receiver<EngineEvent>,
    keep: impl Fn(&EngineEvent) -> bool,
) -> Vec<EngineEvent> {
    let mut found = Vec::new();
    while let Ok(event) = events.try_recv() {
        if keep(&event) {
            found.push(event);
        }
    }
    found
}

fn is_settings_event(event: &EngineEvent) -> bool {
    matches!(event, EngineEvent::GameExtensionSettingsChanged { .. })
}

#[tokio::test]
async fn set_and_read() {
    let (_bed, engine) = open_engine(true, true).await;
    let mut events = engine.subscribe();
    assert!(
        engine
            .game_extension_settings(GAME, ID)
            .await
            .unwrap()
            .is_empty()
    );

    let wanted = map(json!({"line1": {"template": "Playing"}, "unknown": [1]}));
    let set = engine
        .set_game_extension_settings(
            GAME,
            "DEPOT",
            map(json!({"line1": {"template": "Playing"}})),
        )
        .await
        .unwrap();
    assert_eq!(set, map(json!({"line1": {"template": "Playing"}})));
    let seen = drain(&mut events, is_settings_event);
    assert_eq!(
        seen,
        [EngineEvent::GameExtensionSettingsChanged {
            game_id: GAME,
            extension_id: ID.into()
        }]
    );
    let json = serde_json::to_value(&seen[0]).unwrap();
    assert_eq!(json["gameId"], GAME.to_string());
    assert_eq!(json["extensionId"], ID);

    // Unchanged: no event; the whole set is returned.
    let again = engine
        .set_game_extension_settings(GAME, ID, set.clone())
        .await
        .unwrap();
    assert_eq!(again, set);
    assert!(drain(&mut events, is_settings_event).is_empty());
    assert_eq!(
        engine.game_extension_settings(GAME, "depot").await.unwrap(),
        set
    );

    // A key the schema does not know is refused; an empty set clears.
    let refused = engine.set_game_extension_settings(GAME, ID, wanted).await;
    assert_eq!(refused.unwrap_err().code, "extension.invalidGameSettings");
    let cleared = engine
        .set_game_extension_settings(GAME, ID, Map::new())
        .await
        .unwrap();
    assert!(cleared.is_empty());
    assert_eq!(drain(&mut events, is_settings_event).len(), 1);
    engine.shutdown().await;
}

#[tokio::test]
async fn errors_have_codes_and_paths() {
    let (_bed, engine) = open_engine(true, true).await;
    let ok = map(json!({}));
    let missing = engine.game_extension_settings(Uuid::from_u128(9), ID).await;
    assert_eq!(missing.unwrap_err().code, "game.notFound");
    let missing = engine
        .set_game_extension_settings(Uuid::from_u128(9), ID, ok.clone())
        .await;
    assert_eq!(missing.unwrap_err().code, "game.notFound");
    let unknown = engine.game_extension_settings(GAME, "nope").await;
    assert_eq!(unknown.unwrap_err().code, "extension.notFound");
    let unknown = engine
        .set_game_extension_settings(GAME, "nope", ok.clone())
        .await;
    assert_eq!(unknown.unwrap_err().code, "extension.notFound");

    let bad = map(json!({"line1": {"template": 5}, "buttons": [{"url": "a"}, {"url": ""}]}));
    let refused = engine
        .set_game_extension_settings(GAME, ID, bad)
        .await
        .unwrap_err();
    assert_eq!(refused.code, "extension.invalidGameSettings");
    let data = refused.data.unwrap();
    assert_eq!(data["paths"], json!(["/buttons/1/url", "/line1/template"]));
    assert!(
        engine
            .game_extension_settings(GAME, ID)
            .await
            .unwrap()
            .is_empty()
    );
    engine.shutdown().await;

    let (_bed, engine) = engine_without_settings().await;
    let none = engine.set_game_extension_settings(GAME, ID, ok).await;
    assert_eq!(none.unwrap_err().code, "extension.noGameSettings");
    // Reading needs no schema.
    assert!(
        engine
            .game_extension_settings(GAME, ID)
            .await
            .unwrap()
            .is_empty()
    );
    engine.shutdown().await;
}

async fn engine_without_settings() -> (Bed, LapisEngine) {
    open_engine(true, false).await
}

#[tokio::test]
async fn effective_overlay() {
    let (_bed, engine) = open_engine(true, true).await;
    let base = engine
        .effective_game_extension_settings(GAME, ID)
        .await
        .unwrap();
    assert_eq!(base, map(json!({"browsing": "off"})));

    let config = json!({"theme": "dark", "list": [1, 2], "token": SECRET});
    engine.set_extension_config(ID, config).await.unwrap();
    let base = engine
        .effective_game_extension_settings(GAME, ID)
        .await
        .unwrap();
    assert_eq!(
        base,
        map(json!({"browsing": "off", "theme": "dark", "list": [1, 2]}))
    );
    assert!(!serde_json::to_string(&base).unwrap().contains(SECRET));

    let own = map(json!({"line1": {}, "browsing": "on", "theme": null, "list": [3]}));
    engine
        .set_game_extension_settings(GAME, ID, own)
        .await
        .unwrap();
    let wanted = map(json!({
        "line1": {}, "browsing": "on", "theme": null, "list": [3]
    }));
    let effective = engine
        .effective_game_extension_settings(GAME, ID)
        .await
        .unwrap();
    assert_eq!(effective, wanted);
    // The own set only holds what was set.
    let own = engine.game_extension_settings(GAME, ID).await.unwrap();
    assert!(!own.contains_key("token"));

    let from_in =
        crate::game_settings::effective_game_extension_settings_in(engine.inner(), GAME, ID);
    assert_eq!(from_in.unwrap(), wanted);
    engine.shutdown().await;
}
