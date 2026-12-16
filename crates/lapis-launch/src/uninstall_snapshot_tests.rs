//! The safety snapshot covers what a launch snapshot covers.

use lapis_domain::ConfigPathRule;
use lapis_saves::{EMULATOR_RULE, SnapshotCategory, SnapshotStore};

use crate::emulator_save_dir;
use crate::test_support::Fixture;
use crate::uninstall::tests::only;

#[tokio::test]
async fn the_safety_snapshot_holds_config_and_emulator_saves() {
    let f = Fixture::new();
    f.edit(|g| {
        g.config_paths = vec![ConfigPathRule {
            path: "{InstallDir}/cfg/settings.ini".into(),
            snapshot: true,
        }]
    });
    f.put("game/cfg/settings.ini", "config");
    let emulator = emulator_save_dir(&f.path("data"), f.game).join("slot.sav");
    std::fs::create_dir_all(emulator.parent().unwrap()).unwrap();
    std::fs::write(&emulator, "emu").unwrap();
    let launcher = f.launcher().await;

    let report = launcher
        .uninstall(f.game, only(|o| o.files = true))
        .await
        .unwrap();

    let id = report.safety_save_id.unwrap();
    let store = SnapshotStore::new(&f.path("data/save-snapshots"), f.game);
    let kinds: Vec<_> = store
        .load(&id)
        .unwrap()
        .files
        .into_iter()
        .map(|file| (file.category, file.rule))
        .collect();
    assert!(kinds.contains(&(SnapshotCategory::Save, "{InstallDir}/save".to_owned())));
    assert!(kinds.contains(&(SnapshotCategory::Config, "{InstallDir}/cfg".to_owned())));
    assert!(kinds.contains(&(SnapshotCategory::Emulator, EMULATOR_RULE.to_owned())));

    assert!(!f.path("game").exists());
    f.edit(|g| {
        g.state = lapis_domain::GameState::Installed;
        g.install_dir = Some(f.path("game"));
    });
    f.put("game/game.exe", "MZ");
    launcher.restore_saves(f.request(), &id).await.unwrap();
    assert_eq!(f.read("game/cfg/settings.ini"), "config");
}

#[tokio::test]
async fn emulator_saves_alone_get_a_safety_snapshot() {
    let f = Fixture::new();
    f.edit(|g| g.save_paths.clear());
    let emulator = emulator_save_dir(&f.path("data"), f.game).join("slot.sav");
    std::fs::create_dir_all(emulator.parent().unwrap()).unwrap();
    std::fs::write(&emulator, "emu").unwrap();
    let launcher = f.launcher().await;

    let plan = launcher
        .uninstall_plan(f.game, only(|o| o.files = true))
        .await
        .unwrap();
    assert!(plan.safety_snapshot);
    let report = launcher
        .uninstall(f.game, only(|o| o.files = true))
        .await
        .unwrap();

    let id = report.safety_save_id.unwrap();
    let store = SnapshotStore::new(&f.path("data/save-snapshots"), f.game);
    let files = store.load(&id).unwrap().files;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].category, SnapshotCategory::Emulator);
    assert!(f.store.save_entry(f.game, &id).unwrap().is_some());
}

#[tokio::test]
async fn nothing_to_capture_takes_no_safety_snapshot() {
    let f = Fixture::new();
    f.edit(|g| g.save_paths.clear());
    let launcher = f.launcher().await;

    let report = launcher
        .uninstall(f.game, only(|o| o.files = true))
        .await
        .unwrap();

    assert_eq!(report.safety_save_id, None);
}
