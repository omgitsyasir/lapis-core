//! Settings and configs that arrive from another device (`protocol/v1/lapis-sync.md` §3.8).

use std::collections::BTreeMap;

use lapis_domain::{GameEntity, VersionVector};
use serde_json::{Value, json};

use crate::game_settings::tests::{GAME, config_schema, install_with, map, settings_schema};
use crate::test_service::{Rig, SVC, install_service};
use crate::test_sidecar::ID;
use crate::test_support::{Bed, until, wait_until};
use crate::{EngineEvent, LapisEngine};

/// Everything `from` wrote, applied to `to`.
async fn carry(from: &LapisEngine, to: &LapisEngine) {
    let batch = from
        .export_changes(VersionVector::new(), None)
        .await
        .unwrap();
    to.apply_changes(batch).await.unwrap();
}

/// The depot as a newer version knows it: one more setting, and a looser one.
fn newer_settings() -> Value {
    let mut schema = settings_schema();
    schema["properties"]["extra"] = json!({"type": "integer"});
    schema["properties"]["line1"] = json!({"type": "object"});
    schema["properties"]["list"] = json!({"type": "array"});
    schema
}

async fn device(settings: Value) -> (Bed, LapisEngine) {
    let bed = Bed::new();
    bed.seed(71, |game: &mut GameEntity| game.id = GAME);
    install_with(&bed, Some(config_schema()), Some(settings));
    let (engine, _) = bed.open().await;
    (bed, engine)
}

fn game_event(event: &EngineEvent) -> bool {
    matches!(event, EngineEvent::GameExtensionSettingsChanged { .. })
}

#[tokio::test]
async fn merged_game_settings_pass_through() {
    let (_a_bed, a) = device(newer_settings()).await;
    let (_b_bed, b) = device(settings_schema()).await;
    let theirs = map(json!({"line1": {"template": 5}, "extra": 1, "theme": null}));
    a.set_game_extension_settings(GAME, ID, theirs.clone())
        .await
        .unwrap();

    let mut events = b.subscribe();
    carry(&a, &b).await;
    let seen = until(&mut events, game_event).await;
    assert_eq!(
        seen.last(),
        Some(&EngineEvent::GameExtensionSettingsChanged {
            game_id: GAME,
            extension_id: ID.into()
        })
    );
    // Neither the unknown key nor the rejected value is lost.
    assert_eq!(b.game_extension_settings(GAME, ID).await.unwrap(), theirs);
    let effective = b.effective_game_extension_settings(GAME, ID).await.unwrap();
    assert_eq!(effective["extra"], json!(1));
    assert_eq!(effective["line1"], json!({"template": 5}));
    assert_eq!(effective["theme"], Value::Null);

    // Sending them back unchanged is not a write; changing the rejected one is refused.
    let again = b
        .set_game_extension_settings(GAME, ID, theirs.clone())
        .await;
    assert_eq!(again.unwrap(), theirs);
    let mut changed = theirs;
    changed.insert("line1".into(), json!({"template": 6}));
    let refused = b.set_game_extension_settings(GAME, ID, changed).await;
    assert_eq!(refused.unwrap_err().code, "extension.invalidGameSettings");
    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test]
async fn merged_config_restarts_service() {
    let schema = json!({"type": "object", "properties": {"region": {"type": "string"}}});
    let a_bed = Bed::new();
    install_service(&a_bed, |m| m["configSchema"] = schema.clone());
    let (a, _) = a_bed.open().await;
    a.set_extension_config(SVC, json!({"region": "north"}))
        .await
        .unwrap();

    let rig = Rig::with(|m| m["configSchema"] = schema).await;
    wait_until(|| rig.sidecar.spawned() == 1).await;
    wait_until(|| rig.sidecar.params_of("initialize").len() == 1).await;
    let mut events = rig.engine.subscribe();
    carry(&a, &rig.engine).await;

    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::ExtensionConfigChanged { .. })
    })
    .await;
    assert_eq!(
        seen.last(),
        Some(&EngineEvent::ExtensionConfigChanged { id: SVC.into() })
    );
    wait_until(|| rig.sidecar.spawned() == 2).await;
    wait_until(|| rig.sidecar.params_of("initialize").len() == 2).await;
    let methods = rig.sidecar.methods();
    let order: Vec<_> = methods.iter().map(String::as_str).collect();
    assert_eq!(order[..3], ["initialize", "shutdown", "initialize"]);
    let config = rig.engine.extension_config(SVC).await.unwrap();
    assert_eq!(config.value, json!({"region": "north"}));
    a.shutdown().await;
}

#[tokio::test]
async fn merged_config_waits_for_install() {
    let schema = json!({"type": "object", "properties": {"region": {"type": "string"}}});
    let a_bed = Bed::new();
    install_service(&a_bed, |m| m["configSchema"] = schema.clone());
    let (a, _) = a_bed.open().await;
    a.set_extension_config(SVC, json!({"region": "north"}))
        .await
        .unwrap();

    let b_bed = Bed::new();
    let (b, _) = b_bed.open().await;
    let mut events = b.subscribe();
    carry(&a, &b).await;
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::ExtensionConfigChanged { .. })
    })
    .await;
    // Not installed: the entity's own (lowercase) id.
    assert_eq!(
        seen.last(),
        Some(&EngineEvent::ExtensionConfigChanged { id: "relay".into() })
    );
    assert_eq!(
        b.extension_config(SVC).await.unwrap_err().code,
        "extension.notFound"
    );

    install_service(&b_bed, |m| m["configSchema"] = schema);
    b.reload().await.unwrap();
    let config = b.extension_config(SVC).await.unwrap();
    assert_eq!(config.value, json!({"region": "north"}));
    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test]
async fn merged_host_settings_event() {
    let (a, _) = Bed::new().open().await;
    let (b, _) = Bed::new().open().await;
    let changes: BTreeMap<_, _> = [("theme".to_owned(), Some(json!("dark")))].into();
    a.set_host_settings("desktop", changes).await.unwrap();

    let host_event = |e: &EngineEvent| matches!(e, EngineEvent::HostSettingsChanged { .. });
    let mut events = b.subscribe();
    carry(&a, &b).await;
    let seen = until(&mut events, host_event).await;
    assert_eq!(
        seen.last(),
        Some(&EngineEvent::HostSettingsChanged {
            host: "desktop".into()
        })
    );
    let got = b.host_settings("desktop").await.unwrap();
    assert_eq!(got, map(json!({"theme": "dark"})));

    // The same batch again changes nothing and says nothing.
    carry(&a, &b).await;
    while let Ok(event) = events.try_recv() {
        assert!(!host_event(&event), "{event:?}");
    }
    a.shutdown().await;
    b.shutdown().await;
}
