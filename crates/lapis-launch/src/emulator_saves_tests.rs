use std::path::Path;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use lapis_domain::{
    EmulatorSaves, Os, OverlayBinding, OverlayManifest, OverlayTextFile, ProtectionInfo, Runtime,
    overlay_bindings_key,
};

use super::*;
use crate::overlays::tests::FakeOverlays;
use crate::test_support::Fixture;
use crate::{OverlayApplier, OverlayRefusal, ProcessSpec};

/// The fake overlay applier, which also knows `lapis-emu-steam` for an emulator.
#[derive(Debug)]
struct Emulators;

impl OverlayApplier for Emulators {
    fn apply(
        &self,
        game_root: &Path,
        binding: &OverlayBinding,
        protection: &ProtectionInfo,
        now: DateTime<Utc>,
    ) -> std::result::Result<OverlayManifest, OverlayRefusal> {
        FakeOverlays.apply(game_root, binding, protection, now)
    }

    fn is_emulator(&self, binding: &OverlayBinding) -> bool {
        binding.extension_id == "lapis-emu-steam"
    }
}

fn bind(f: &Fixture, extension: &str) {
    let binding = OverlayBinding {
        extension_id: extension.to_owned(),
        confirmed: false,
        extra_files: vec![OverlayTextFile {
            path: "added/emu.txt".to_owned(),
            text: "x".to_owned(),
        }],
    };
    f.store
        .set_setting(&overlay_bindings_key(f.game), &vec![binding])
        .unwrap();
}

/// Launches and ends the game; returns every spec the runner saw.
async fn launch(f: &Fixture) -> Vec<ProcessSpec> {
    let (launcher, _) = f.open_with(Os::Windows, Arc::new(Emulators)).await;
    let handle = launcher.launch(f.request()).await.unwrap();
    f.runner.exit(0);
    handle.wait().await;
    f.runner.specs()
}

fn game_spec(specs: &[ProcessSpec]) -> &ProcessSpec {
    specs
        .iter()
        .find(|s| s.program.ends_with("game.exe"))
        .unwrap()
}

fn value(spec: &ProcessSpec) -> Vec<&String> {
    let named = |k: &&String| k.eq_ignore_ascii_case("GseSavePath");
    spec.env.keys().filter(named).collect()
}

#[tokio::test]
async fn a_per_game_folder_is_given_to_the_game_but_not_to_its_scripts() {
    let f = Fixture::new();
    bind(&f, "lapis-emu-steam");
    f.edit(|g| g.scripts.pre_launch = f.hook("pre"));

    let specs = launch(&f).await;

    let dir = emulator_save_dir(&f.path("data"), f.game);
    assert_eq!(game_spec(&specs).env["GseSavePath"], dir.to_string_lossy());
    assert!(dir.is_dir());
    let pre = specs.iter().find(|s| s.program.ends_with("pre")).unwrap();
    assert!(value(pre).is_empty());
}

#[tokio::test]
async fn the_actions_own_value_stands_whatever_its_case() {
    let f = Fixture::new();
    bind(&f, "lapis-emu-steam");
    f.edit(|g| {
        g.actions[0]
            .env
            .insert("gsesavepath".to_owned(), "mine".to_owned());
    });

    let specs = launch(&f).await;

    let spec = game_spec(&specs);
    assert_eq!(value(spec), ["gsesavepath"]);
    assert_eq!(spec.env["gsesavepath"], "mine");
    assert!(!emulator_save_dir(&f.path("data"), f.game).exists());
}

#[tokio::test]
async fn shared_mode_and_a_game_without_an_emulator_get_nothing() {
    let f = Fixture::new();
    bind(&f, "lapis-emu-steam");
    f.store
        .set_setting(&lapis_domain::emulator_saves_key(), &EmulatorSaves::Shared)
        .unwrap();
    let specs = launch(&f).await;
    assert!(value(game_spec(&specs)).is_empty());
    assert!(!emulator_save_dir(&f.path("data"), f.game).exists());

    let f = Fixture::new();
    bind(&f, "lapis-hud-x");
    let specs = launch(&f).await;
    assert!(value(game_spec(&specs)).is_empty());
    let f = Fixture::new();
    let specs = launch(&f).await;
    assert!(value(game_spec(&specs)).is_empty());
    assert!(!emulator_save_dir(&f.path("data"), f.game).exists());
}

#[test]
fn wine_and_proton_get_the_z_drive_form() {
    let dir = Path::new("/home/u/.local/share/lapis/emulator-saves/abc");
    assert_eq!(gse_value(dir, Runtime::Native), dir.to_string_lossy());
    for runtime in [Runtime::Wine, Runtime::Proton] {
        let value = gse_value(dir, runtime);
        assert_eq!(
            value,
            "Z:\\home\\u\\.local\\share\\lapis\\emulator-saves\\abc"
        );
    }
}

#[test]
fn the_folder_is_named_by_the_record_id() {
    let id = uuid::Uuid::new_v4();
    let dir = emulator_save_dir(Path::new("data"), id);
    assert_eq!(
        dir,
        Path::new("data")
            .join("emulator-saves")
            .join(id.to_string())
    );
}
