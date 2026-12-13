use chrono::Utc;
use lapis_domain::{ApprovalState, EmulatorSaves, ExtensionKind, InstalledExtension};
use uuid::Uuid;

use crate::overlays::is_emulator;
use crate::test_support::Bed;

fn extension(id: &str, kind: ExtensionKind, provides: &[&str]) -> InstalledExtension {
    InstalledExtension {
        id: id.to_owned(),
        version: "1.0.0".to_owned(),
        kind,
        display_name: id.to_owned(),
        enabled: true,
        is_executable: false,
        folder: String::new(),
        source_key: String::new(),
        publisher_key: None,
        installed_at: Utc::now(),
        provides: provides.iter().map(|&p| p.to_owned()).collect(),
        permissions: Vec::new(),
        approval: ApprovalState::default(),
        problem: None,
    }
}

#[test]
fn an_emulator_is_an_overlay_named_or_providing_one() {
    use ExtensionKind::{MetadataProvider, Overlay};
    assert!(is_emulator(&extension("lapis-emu-steam", Overlay, &[])));
    assert!(is_emulator(&extension("LAPIS-EMU-Epic", Overlay, &[])));
    assert!(is_emulator(&extension(
        "Other",
        Overlay,
        &["overlay:emu-gog"]
    )));
    assert!(!is_emulator(&extension(
        "lapis-hud-x",
        Overlay,
        &["overlay:hud"]
    )));
    assert!(!is_emulator(&extension(
        "lapis-emu-steam",
        MetadataProvider,
        &[]
    )));
    assert!(!is_emulator(&extension("é", Overlay, &[])));
}

#[tokio::test]
async fn the_mode_defaults_to_per_game_and_round_trips() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    assert_eq!(
        engine.emulator_saves_mode().await.unwrap(),
        EmulatorSaves::PerGame
    );
    engine
        .set_emulator_saves_mode(EmulatorSaves::Shared)
        .await
        .unwrap();
    assert_eq!(
        engine.emulator_saves_mode().await.unwrap(),
        EmulatorSaves::Shared
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn the_folder_is_reported_not_created() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;

    let found = engine.emulator_save_dir(id).await.unwrap();
    assert_eq!(
        found.path,
        bed.path("data").join("emulator-saves").join(id.to_string())
    );
    assert!(!found.exists && found.mode == EmulatorSaves::PerGame);
    assert!(!found.path.exists());

    std::fs::create_dir_all(&found.path).unwrap();
    engine
        .set_emulator_saves_mode(EmulatorSaves::Shared)
        .await
        .unwrap();
    let found = engine.emulator_save_dir(id).await.unwrap();
    assert!(found.exists && found.mode == EmulatorSaves::Shared);
    let json = serde_json::to_value(&found).unwrap();
    assert_eq!(json["mode"], "shared");

    let unknown = engine.emulator_save_dir(Uuid::new_v4()).await.unwrap_err();
    assert_eq!(unknown.code, "game.notFound");
    engine.shutdown().await;
}
