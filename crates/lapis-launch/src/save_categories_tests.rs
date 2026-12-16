//! Config and emulator saves through the launcher's own snapshot and restore.

use lapis_domain::ConfigPathRule;
use lapis_saves::{EMULATOR_RULE, SnapshotCategory, SnapshotStore};

use crate::emulator_save_dir;
use crate::test_support::Fixture;

fn emulator_file(f: &Fixture, name: &str) -> std::path::PathBuf {
    emulator_save_dir(&f.path("data"), f.game).join(name)
}

fn write(path: &std::path::Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[tokio::test]
async fn emulator_and_config_files_round_trip() {
    let f = Fixture::new();
    f.edit(|g| {
        g.config_paths = vec![ConfigPathRule {
            path: "{InstallDir}/cfg/settings.ini".into(),
            snapshot: true,
        }]
    });
    f.put("game/cfg/settings.ini", "config before");
    write(&emulator_file(&f, "slot.sav"), "emu before");
    let launcher = f.launcher().await;

    let id = launcher
        .snapshot_saves(f.request())
        .await
        .unwrap()
        .fingerprint
        .unwrap();
    let store = SnapshotStore::new(&f.path("data/save-snapshots"), f.game);
    let snapshot = store.load(&id).unwrap();
    let kinds: Vec<_> = snapshot
        .files
        .iter()
        .map(|file| (file.category, file.rule.as_str()))
        .collect();
    assert!(kinds.contains(&(SnapshotCategory::Emulator, EMULATOR_RULE)));
    assert!(kinds.contains(&(SnapshotCategory::Config, "{InstallDir}/cfg")));

    f.put("game/cfg/settings.ini", "config after");
    write(&emulator_file(&f, "slot.sav"), "emu after");
    write(&emulator_file(&f, "added.sav"), "new");
    launcher.restore_saves(f.request(), &id).await.unwrap();

    assert_eq!(f.read("game/cfg/settings.ini"), "config before");
    let slot = std::fs::read_to_string(emulator_file(&f, "slot.sav")).unwrap();
    assert_eq!(slot, "emu before");
    assert!(!emulator_file(&f, "added.sav").exists());
}

#[tokio::test]
async fn a_profile_without_files_swaps_the_config_rules() {
    let f = Fixture::new();
    f.edit(|g| {
        g.config_paths = vec![ConfigPathRule {
            path: "{InstallDir}/video.ini".into(),
            snapshot: false,
        }];
        g.config_profiles[0].files.clear();
    });
    let stored = format!(
        "data/config-profiles/{}/rules/_InstallDir__video.ini",
        f.game
    );
    f.put(&stored, "tv video");
    let launcher = f.launcher().await;

    let handle = launcher.launch(f.request()).await.unwrap();
    assert_eq!(f.read("game/video.ini"), "tv video");
    f.runner.exit(0);
    handle.wait().await;

    assert_eq!(f.read("game/video.ini"), "host video");
}
