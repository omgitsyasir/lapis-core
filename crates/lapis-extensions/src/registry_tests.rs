use lapis_domain::{ConnectivityMode, ConnectivityState, ExtensionKind, OverlayRole, Permission};

use crate::ExtensionError;
use crate::test_support::{
    Fixture, LISTED_FILES, PACK_FILES, install, listed, manifest, pack, write,
};

#[test]
fn only_server_capabilities_depend_on_the_server() {
    let fixture = Fixture::new();
    let mut remote = listed("remote");
    remote.permissions = vec![Permission::Server];
    install(&fixture.root, &remote, LISTED_FILES);
    let mut local = listed("local");
    local.permissions = vec![Permission::Network];
    install(&fixture.root, &local, LISTED_FILES);
    fixture.reload();
    fixture.enable("remote");
    fixture.enable("local");

    let keys = |mode| -> Vec<String> {
        let state = ConnectivityState {
            mode,
            ..Default::default()
        };
        let registry = fixture.manager.registry(&state).unwrap();
        registry.remote.into_iter().map(|d| d.key).collect()
    };
    use ConnectivityMode::*;
    assert_eq!(keys(Local), ["remote:local"]);
    assert_eq!(keys(ServerOffline), ["remote:local"]);
    assert_eq!(keys(ServerConnected), ["remote:local", "remote:remote"]);
}

#[test]
fn a_metadata_provider_has_a_list_of_its_own() {
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("bin/meta.exe", b"program")];
    let mut provider = manifest("meta", ExtensionKind::MetadataProvider, files);
    provider.entry_points = vec!["bin/meta.exe".into()];
    provider.provides = vec!["metadata:steam".into()];
    let folder = install(&fixture.root, &provider, files);
    fixture.reload();
    let record = fixture.record("meta");
    assert!(record.is_executable && !record.enabled);
    assert_eq!(record.problem, None);
    assert_eq!(fixture.reasons("meta"), "");
    let registry = || fixture.manager.registry(&Default::default()).unwrap();
    assert!(registry().metadata.is_empty(), "it needs enabling");

    // Enabling is all it takes for a package that can run code.
    fixture.enable("meta");
    let listed = registry();
    assert_eq!(listed.metadata[0].key, "metadata:steam");
    assert!(listed.find("metadata:steam").is_some());
    assert!(listed.remote.is_empty() && listed.service.is_empty());
    let target = fixture
        .manager
        .sidecar_target("metadata:steam", &Default::default())
        .unwrap();
    assert_eq!(target.extension_id, "meta");
    assert!(target.program.ends_with("bin/meta.exe"));

    // A listed file that changed fails the integrity check at the next use.
    write(&folder.join("bin/meta.exe"), b"tampered");
    let integrity = |e: ExtensionError| matches!(e, ExtensionError::Integrity { .. });
    let error = fixture
        .manager
        .sidecar_target("metadata:steam", &Default::default())
        .unwrap_err();
    assert!(integrity(error));
    assert!(integrity(
        fixture.manager.set_enabled("meta", true).unwrap_err()
    ));
    assert!(registry().metadata.is_empty());
}

#[test]
fn the_lowest_id_wins_a_shared_key() {
    let fixture = Fixture::new();
    for id in ["zeta", "Beta", "alpha"] {
        let mut claim = listed(id);
        claim.provides = vec!["remote:shared".into()];
        install(&fixture.root, &claim, LISTED_FILES);
    }
    fixture.reload();
    for id in ["zeta", "Beta", "alpha"] {
        fixture.enable(id);
    }

    let registry = fixture.manager.registry(&Default::default()).unwrap();
    assert_eq!(registry.remote.len(), 1);
    assert_eq!(registry.remote[0].extension_id, "alpha");
    let ignored: Vec<_> = registry.conflicts.iter().map(|c| &c.ignored).collect();
    assert_eq!(ignored, ["Beta", "zeta"]);

    fixture.manager.set_enabled("alpha", false).unwrap();
    let registry = fixture.manager.registry(&Default::default()).unwrap();
    assert_eq!(registry.remote[0].extension_id, "Beta");
}

#[test]
fn remote_and_service_are_listed_but_never_run() {
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("bin/run.exe", b"program")];
    for (id, kind, key) in [
        ("far", ExtensionKind::Remote, "remote:far"),
        ("bg", ExtensionKind::Service, "service:bg"),
    ] {
        let mut program = manifest(id, kind, files);
        program.entry_points = vec!["bin/run.exe".into()];
        program.provides = vec![key.into()];
        program.remote = (kind == ExtensionKind::Remote).then(crate::test_support::remote_section);
        install(&fixture.root, &program, files);
    }
    fixture.reload();
    fixture.enable("far");
    fixture.enable("bg");

    let registry = fixture.manager.registry(&Default::default()).unwrap();
    assert_eq!(registry.remote[0].key, "remote:far");
    assert_eq!(registry.service[0].key, "service:bg");
    for key in ["remote:far", "service:bg"] {
        let error = fixture
            .manager
            .sidecar_target(key, &Default::default())
            .unwrap_err();
        assert!(matches!(error, ExtensionError::NotRunnable(_)), "{error:?}");
    }
}

#[test]
fn overlay_entries_carry_their_role_and_namespace() {
    let fixture = Fixture::new();
    install(&fixture.root, &pack("Plain", "1.0.0"), PACK_FILES);
    let mut emulator = pack("Emu", "1.0.0");
    emulator.provides = vec!["overlay:emu".into()];
    if let Some(rules) = emulator.overlay.as_mut() {
        rules.role = OverlayRole::Emulator;
        rules.emulates = Some("steam".into());
    }
    install(&fixture.root, &emulator, PACK_FILES);
    install(&fixture.root, &listed("far"), LISTED_FILES);
    fixture.reload();
    for id in ["Plain", "Emu", "far"] {
        fixture.enable(id);
    }

    let registry = fixture.manager.registry(&Default::default()).unwrap();
    let emu = &registry.overlay[0];
    assert_eq!(emu.key, "overlay:emu");
    assert_eq!(emu.overlay_role, Some(OverlayRole::Emulator));
    assert_eq!(emu.emulates.as_deref(), Some("steam"));
    let plain = &registry.overlay[1];
    assert_eq!(
        (plain.overlay_role, &plain.emulates),
        (Some(OverlayRole::Patch), &None)
    );
    let remote = &registry.remote[0];
    assert_eq!((remote.overlay_role, &remote.emulates), (None, &None));
}
