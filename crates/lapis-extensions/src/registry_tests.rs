use lapis_domain::{ConnectivityMode, ConnectivityState, ExtensionKind, Permission};

use crate::test_support::{Fixture, PRESET_FILES, install, manifest, preset, sign};

#[test]
fn only_server_capabilities_depend_on_the_server() {
    let fixture = Fixture::new();
    let mut remote = preset("remote");
    remote.permissions = vec![Permission::Server];
    install(&fixture.root, &remote, PRESET_FILES);
    let mut local = preset("local");
    local.permissions = vec![Permission::Network];
    install(&fixture.root, &local, PRESET_FILES);
    fixture.reload();

    let keys = |mode| -> Vec<String> {
        let state = ConnectivityState {
            mode,
            ..Default::default()
        };
        let registry = fixture.manager.registry(&state).unwrap();
        registry.preset.into_iter().map(|d| d.key).collect()
    };
    use ConnectivityMode::*;
    assert_eq!(keys(Local), ["preset:local"]);
    assert_eq!(keys(ServerOffline), ["preset:local"]);
    assert_eq!(keys(ServerConnected), ["preset:local", "preset:remote"]);
}

#[test]
fn a_metadata_provider_has_a_list_of_its_own() {
    let fixture = Fixture::new();
    let files: &[(&str, &[u8])] = &[("bin/meta.exe", b"program")];
    let mut provider = manifest("meta", ExtensionKind::MetadataProvider, files);
    provider.entry_points = vec!["bin/meta.exe".into()];
    provider.provides = vec!["metadata:steam".into()];
    sign(&mut provider);
    install(&fixture.root, &provider, files);
    fixture.reload();
    let registry = || fixture.manager.registry(&Default::default()).unwrap();
    assert!(registry().metadata.is_empty(), "it needs approval");

    fixture.enable("meta", "1.0.0");
    let registry = registry();
    assert_eq!(registry.metadata[0].key, "metadata:steam");
    assert!(registry.find("metadata:steam").is_some());
    assert!(registry.preset.is_empty());
}

#[test]
fn the_lowest_id_wins_a_shared_key() {
    let fixture = Fixture::new();
    for id in ["zeta", "Beta", "alpha"] {
        let mut claim = preset(id);
        claim.provides = vec!["preset:shared".into()];
        install(&fixture.root, &claim, PRESET_FILES);
    }
    fixture.reload();

    let registry = fixture.manager.registry(&Default::default()).unwrap();
    assert_eq!(registry.preset.len(), 1);
    assert_eq!(registry.preset[0].extension_id, "alpha");
    let ignored: Vec<_> = registry.conflicts.iter().map(|c| &c.ignored).collect();
    assert_eq!(ignored, ["Beta", "zeta"]);

    fixture.manager.set_enabled("alpha", false).unwrap();
    let registry = fixture.manager.registry(&Default::default()).unwrap();
    assert_eq!(registry.preset[0].extension_id, "Beta");
}
