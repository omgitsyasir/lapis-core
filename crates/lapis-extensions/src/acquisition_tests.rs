#[cfg(windows)]
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use lapis_domain::{CanonicalId, ConnectivityState, ExtensionKind, ExtensionManifest, Permission};
use lapis_transfers::{
    AcquisitionContext, CancelSignal, LayeredProviders, ProgressReporter, ProviderError,
    ProviderSource, StaticProviders,
};
use tokio::sync::watch;

use super::*;
use crate::target::resolve_entry;
use crate::test_support::{
    CountingRunner, Fixture, PACK_FILES, PRESET_FILES, at, install, manifest, pack, preset,
    publisher, sign, write,
};
use crate::{ExtensionError, SidecarConfig, SidecarTarget};

const FILES: &[(&str, &[u8])] = &[("bin/tool.exe", b"program")];
const KEY: &str = "acquisition:depot";

fn depot(edit: impl FnOnce(&mut ExtensionManifest)) -> ExtensionManifest {
    let mut depot = manifest("Depot", ExtensionKind::Acquisition, FILES);
    depot.provides = vec![KEY.into()];
    depot.entry_points = vec!["bin/tool.exe".into()];
    edit(&mut depot);
    sign(&mut depot);
    depot
}

struct Setup {
    f: Fixture,
    folder: PathBuf,
    runner: Arc<CountingRunner>,
    host: Arc<SidecarHost>,
    connectivity: watch::Sender<ConnectivityState>,
}

impl Setup {
    fn new(manifest: &ExtensionManifest) -> Self {
        Self::with_files(manifest, FILES)
    }

    fn with_files(manifest: &ExtensionManifest, files: &[(&str, &[u8])]) -> Self {
        let f = Fixture::new();
        let folder = install(&f.root, manifest, files);
        f.reload();
        let runner = Arc::new(CountingRunner::default());
        let connectivity = watch::Sender::new(ConnectivityState::default());
        let host = Arc::new(SidecarHost::new(
            Arc::clone(&f.manager),
            runner.clone(),
            f.dir.path().join("data"),
            connectivity.subscribe(),
            SidecarConfig::default(),
        ));
        Self {
            f,
            folder,
            runner,
            host,
            connectivity,
        }
    }

    fn enabled(manifest: &ExtensionManifest) -> Self {
        let setup = Self::new(manifest);
        setup.f.enable(&manifest.id, &manifest.version);
        setup
    }

    async fn run(&self, key: &str) -> Result<(), ProviderError> {
        let (_sender, cancel) = CancelSignal::new();
        let context = AcquisitionContext {
            job_id: uuid::Uuid::new_v4(),
            canonical_id: CanonicalId::steam(70),
            title: "Game".into(),
            staging_dir: self.f.dir.path().join("staging"),
            driver_state: None,
            attempt: 1,
            progress: ProgressReporter::default(),
            cancel,
        };
        self.host.run_acquire(key, context).await.map(drop)
    }

    async fn refused(&self, key: &str) -> ProviderError {
        let error = self.run(key).await.unwrap_err();
        assert_eq!(error.code, "extension.unusable");
        assert!(!error.retryable);
        assert!(error.action.is_some());
        assert_eq!(self.runner.spawns(), 0);
        error
    }

    fn target(&self, key: &str) -> crate::Result<SidecarTarget> {
        self.f
            .manager
            .sidecar_target(key, &self.connectivity.borrow())
    }
}

#[tokio::test]
async fn a_usable_package_is_started_once() {
    let setup = Setup::enabled(&depot(|_| {}));
    setup.run(KEY).await.unwrap();

    assert_eq!(setup.runner.spawns(), 1);
    let spec = setup.runner.0.lock().unwrap()[0].clone();
    let folder = std::path::absolute(&setup.folder).unwrap();
    assert_eq!(spec.program, folder.join("bin").join("tool.exe"));
    let data = setup.f.dir.path().join("data/extension-data/depot");
    assert_eq!(spec.cwd, std::path::absolute(data).unwrap());
    assert!(spec.cwd.is_dir());
    assert!(spec.args.is_empty());
    for (name, value) in &spec.env {
        match name.to_str().unwrap() {
            "LAPIS_EXTENSION_ID" => assert_eq!(value, "Depot"),
            "LAPIS_EXTENSION_DATA_DIR" => assert_eq!(value, spec.cwd.as_os_str()),
            "LAPIS_PROTOCOL_VERSION" => assert_eq!(value, "1"),
            "PATH" | "SystemRoot" | "TEMP" | "TMP" | "HOME" | "TMPDIR" => {}
            other => panic!("unexpected variable {other}"),
        }
    }
}

#[tokio::test]
async fn a_disabled_or_unapproved_package_is_not_started() {
    let setup = Setup::new(&depot(|_| {}));
    setup.refused(KEY).await;

    setup.f.manager.trust_publisher(&publisher()).unwrap();
    setup.refused(KEY).await;

    setup.f.enable("Depot", "1.0.0");
    setup.f.manager.set_enabled("Depot", false).unwrap();
    setup.refused(KEY).await;
}

#[tokio::test]
async fn approval_revoked_after_the_lookup_is_not_started() {
    let setup = Setup::enabled(&depot(|_| {}));
    let providers = ExtensionProviders::new(Arc::clone(&setup.host));
    let found = providers.find("depot");
    assert!(found.is_some());

    assert!(setup.f.manager.revoke_approval("Depot", "1.0.0").unwrap());
    setup.refused(KEY).await;
}

#[tokio::test]
async fn files_tampered_with_after_approval_are_not_started() {
    let setup = Setup::enabled(&depot(|_| {}));
    write(&setup.folder.join("bin/tool.exe"), b"changed");
    let error = setup.refused(KEY).await;
    assert!(error.message.contains("bin/tool.exe"), "{}", error.message);
}

#[tokio::test]
async fn a_package_without_a_program_is_not_started() {
    let setup = Setup::enabled(&depot(|m| m.entry_points.clear()));
    assert!(matches!(
        setup.target(KEY),
        Err(ExtensionError::NotRunnable(_))
    ));
    setup.refused(KEY).await;
}

#[tokio::test]
async fn overlays_and_presets_are_not_started() {
    let setup = Setup::new(&depot(|_| {}));
    install(&setup.f.root, &pack("Pack", "1.0.0"), PACK_FILES);
    install(&setup.f.root, &preset("Data"), PRESET_FILES);
    setup.f.reload();
    setup.f.enable("Pack", "1.0.0");

    for key in ["overlay:steam", "preset:data"] {
        assert!(matches!(
            setup.target(key),
            Err(ExtensionError::NotRunnable(_))
        ));
        setup.refused(key).await;
    }
}

#[tokio::test]
async fn the_server_permission_needs_the_server() {
    let setup = Setup::enabled(&depot(|m| m.permissions = vec![Permission::Server]));
    setup.refused(KEY).await;

    let online = ConnectivityState::from_probe(Some("https://lapis.test"), true, true, 0);
    setup.connectivity.send_replace(online);
    setup.run(KEY).await.unwrap();
    assert_eq!(setup.runner.spawns(), 1);
}

#[tokio::test]
async fn an_entry_point_outside_the_package_is_never_started() {
    let setup = Setup::new(&depot(|m| m.entry_points = vec!["../tool.exe".into()]));
    setup.f.manager.trust_publisher(&publisher()).unwrap();
    assert!(setup.f.manager.approve("Depot", "1.0.0", at(2)).is_err());
    setup.refused(KEY).await;

    // The check at spawn time does not lean on the manifest having been validated.
    write(&setup.folder.join("../outside.exe"), b"program");
    let outside = resolve_entry(&setup.folder, "../outside.exe").unwrap_err();
    assert!(outside.contains("outside"), "{outside}");
    assert!(resolve_entry(&setup.folder, "bin").is_err());
    assert!(resolve_entry(&setup.folder, "missing.exe").is_err());
    assert!(resolve_entry(&setup.folder, "bin/tool.exe").is_ok());
}

#[cfg(windows)]
#[tokio::test]
async fn an_entry_point_windows_would_swap_for_an_exe_is_never_started() {
    const SHADOWED: &[(&str, &[u8])] = &[("bin/tool", b"program"), ("bin/tool.exe", b"other")];
    let shadowed = depot(|m| {
        m.files = manifest("Depot", ExtensionKind::Acquisition, SHADOWED).files;
        m.entry_points = vec!["bin/tool".into()];
    });
    let setup = Setup::with_files(&shadowed, SHADOWED);
    setup.f.enable("Depot", "1.0.0");

    let error = setup.refused(KEY).await;
    assert!(error.message.contains("bin/tool.exe"), "{}", error.message);

    fs::remove_file(setup.folder.join("bin/tool.exe")).unwrap();
    assert!(resolve_entry(&setup.folder, "bin/tool").is_ok());
}

#[test]
fn a_provider_follows_enabling_without_a_rebuild() {
    let setup = Setup::new(&depot(|_| {}));
    let providers = ExtensionProviders::new(Arc::clone(&setup.host));
    assert!(providers.find("depot").is_none());

    setup.f.enable("Depot", "1.0.0");
    assert_eq!(providers.find("depot").unwrap().key(), "depot");
    assert_eq!(providers.find("depot.steam").unwrap().key(), "depot");
    assert!(providers.find("torrent").is_none());

    setup.f.manager.set_enabled("Depot", false).unwrap();
    assert!(providers.find("depot").is_none());
}

#[test]
fn a_built_in_provider_keeps_its_key() {
    let setup = Setup::enabled(&depot(|_| {}));
    let extensions = Arc::new(ExtensionProviders::new(Arc::clone(&setup.host)));
    let builtin = extensions.find("depot").unwrap();
    let layered = LayeredProviders(vec![
        Arc::new(StaticProviders::new(vec![builtin.clone()])),
        extensions,
    ]);
    assert!(Arc::ptr_eq(&layered.find("depot").unwrap(), &builtin));
}
