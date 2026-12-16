use lapis_domain::{ConnectivityMode, ConnectivityState, Dataset, Permission};

use crate::ExtensionError;
use crate::test_support::{Fixture, LISTED_FILES, PACK_FILES, install, listed, pack};

fn connected() -> ConnectivityState {
    ConnectivityState {
        mode: ConnectivityMode::ServerConnected,
        ..Default::default()
    }
}

fn fixture() -> Fixture {
    let f = Fixture::new();
    let mut far = listed("Far");
    if let Some(remote) = far.remote.as_mut() {
        remote.datasets = Some(vec![Dataset::Saves]);
        remote.max_instances = Some(2);
    }
    install(&f.root, &far, LISTED_FILES);
    install(&f.root, &pack("Pack", "1.0.0"), PACK_FILES);
    f.reload();
    f
}

#[test]
fn a_remote_lists_its_section_in_any_case() {
    let f = fixture();

    let info = f.manager.remote_info("FAR").unwrap();

    assert_eq!(info.extension_id, "Far");
    assert_eq!(info.display_name, "Far");
    assert!(!info.enabled, "an executable package starts disabled");
    assert_eq!(info.manifest.datasets_or_all(), [Dataset::Saves]);
    assert_eq!(info.manifest.max_instances, Some(2));
    f.enable("Far");
    assert!(f.manager.remote_info("far").unwrap().enabled);
}

#[test]
fn other_kinds_and_unknown_ids_are_refused() {
    let f = fixture();
    assert!(
        matches!(f.manager.remote_info("Pack"), Err(ExtensionError::NotARemote(id)) if id == "Pack")
    );
    assert!(matches!(
        f.manager.remote_info("nope"),
        Err(ExtensionError::NotFound(_))
    ));
}

#[test]
fn a_daemon_target_is_the_first_entry_point_of_an_enabled_sound_remote() {
    let f = fixture();
    f.enable("Far");

    let target = f
        .manager
        .daemon_target("far", &ConnectivityState::default())
        .unwrap();

    assert_eq!(target.extension_id, "Far");
    assert_eq!(target.capability_key, "remote:far");
    assert!(
        target.program.ends_with("data/saves.json") || target.program.ends_with("data\\saves.json")
    );
    assert!(target.package_folder.is_absolute());
}

#[test]
fn a_daemon_target_is_refused_unless_it_may_run() {
    let f = fixture();
    let connected = ConnectivityState::default();
    assert!(matches!(
        f.manager.daemon_target("Far", &connected),
        Err(ExtensionError::Disabled(_))
    ));
    assert!(matches!(
        f.manager.daemon_target("Pack", &connected),
        Err(ExtensionError::NotARemote(_))
    ));
    assert!(matches!(
        f.manager.daemon_target("none", &connected),
        Err(ExtensionError::NotFound(_))
    ));

    f.enable("Far");
    std::fs::write(f.root.join("Far/1.0.0/data/saves.json"), b"changed").unwrap();
    assert!(matches!(
        f.manager.daemon_target("Far", &connected),
        Err(ExtensionError::Integrity { .. })
    ));
}

#[test]
fn a_server_remote_is_not_usable_while_offline() {
    let f = Fixture::new();
    let mut far = listed("Far");
    far.permissions = vec![Permission::Server];
    install(&f.root, &far, LISTED_FILES);
    f.reload();
    f.enable("Far");

    assert!(f.manager.daemon_target("Far", &connected()).is_ok());
    let error = f
        .manager
        .daemon_target("Far", &ConnectivityState::default())
        .unwrap_err();
    assert!(
        matches!(error, ExtensionError::NotUsable { .. }),
        "{error:?}"
    );
}

#[test]
fn a_one_shot_target_is_still_refused_for_a_remote() {
    let f = fixture();
    f.enable("Far");
    let error = f
        .manager
        .sidecar_target("remote:far", &ConnectivityState::default())
        .unwrap_err();
    assert!(matches!(error, ExtensionError::NotRunnable(_)), "{error:?}");
}
