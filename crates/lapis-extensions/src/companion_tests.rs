use std::path::PathBuf;

use lapis_domain::{ConnectivityState, ExtensionKind};

use crate::test_support::{Fixture, install, manifest, sign};

const FILES: &[(&str, &[u8])] = &[("bin/hud.exe", b"program")];

fn installed_hud(fixture: &Fixture) -> PathBuf {
    let mut hud = manifest("Hud", ExtensionKind::Companion, FILES);
    hud.entry_points = vec!["bin/hud.exe".into()];
    hud.provides = vec!["companion:hud".into()];
    sign(&mut hud);
    let folder = install(&fixture.root, &hud, FILES);
    fixture.reload();
    folder
}

#[test]
fn only_an_approved_and_enabled_companion_is_started() {
    let fixture = Fixture::new();
    let state = ConnectivityState::default();
    let data = fixture.dir.path().join("data");
    let installed = || fixture.manager.companion_installed(&state);
    let target = || fixture.manager.companion_target(&state, &data).unwrap();
    assert!(!installed() && target().is_none());

    let folder = installed_hud(&fixture);
    assert!(!installed() && target().is_none(), "it needs approval");
    assert!(fixture.record("Hud").is_executable);

    fixture.enable("Hud", "1.0.0");
    let registry = fixture.manager.registry(&state).unwrap();
    assert_eq!(registry.companion[0].key, "companion:hud");
    assert!(installed());
    let (target_now, data_dir) = target().unwrap();
    assert_eq!(target_now.program, folder.join("bin/hud.exe"));
    assert_eq!(data_dir, data.join("extension-data/hud"));
    assert!(data_dir.is_dir());

    fixture.manager.set_enabled("Hud", false).unwrap();
    assert!(!installed() && target().is_none());
}

#[test]
fn a_changed_program_is_refused_when_it_is_to_start() {
    let fixture = Fixture::new();
    let folder = installed_hud(&fixture);
    fixture.enable("Hud", "1.0.0");
    std::fs::write(folder.join("bin/hud.exe"), b"tampered").unwrap();

    let state = ConnectivityState::default();
    let data = fixture.dir.path().join("data");
    assert!(fixture.manager.companion_installed(&state));
    assert!(fixture.manager.companion_target(&state, &data).is_err());
}
