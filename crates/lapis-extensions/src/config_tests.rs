use std::fs;
use std::sync::Arc;

use lapis_domain::{CanonicalId, ConnectivityState, ExtensionKind, ExtensionManifest};
use lapis_transfers::{AcquisitionContext, CancelSignal, ProgressReporter};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::test_support::{CountingRunner, Fixture, install, manifest};
use crate::{ExtensionError, SidecarConfig, SidecarHost};

const FILES: &[(&str, &[u8])] = &[("bin/tool.exe", b"program")];
const KEY: &str = "acquisition:depot";
const SECRET: &str = "hunter2-very-secret";

fn schema() -> Value {
    json!({"type": "object", "required": ["host"], "properties": {
        "host": {"type": "string", "minLength": 1},
        "port": {"type": "integer", "maximum": 65535, "default": 8080},
        "token": {"type": "string", "format": "secret"}
    }})
}

fn depot(schema: Option<Value>) -> ExtensionManifest {
    let mut depot = manifest("Depot", ExtensionKind::Acquisition, FILES);
    depot.provides = vec![KEY.into()];
    depot.entry_points = vec!["bin/tool.exe".into()];
    depot.config_schema = schema;
    depot
}

fn fixture(schema: Option<Value>) -> Fixture {
    let fixture = Fixture::new();
    install(&fixture.root, &depot(schema), FILES);
    fixture.reload();
    fixture
}

#[test]
fn a_config_round_trips_with_defaults_and_without_secrets() {
    let f = fixture(Some(schema()));
    let empty = f.manager.extension_config("depot").unwrap();
    assert_eq!(empty.schema, Some(schema()));
    assert_eq!(empty.value, json!({"port": 8080}));

    let given = json!({"host": "nas", "token": SECRET, "extra": true});
    let id = f.manager.set_extension_config("DEPOT", &given).unwrap();
    assert_eq!(id, "Depot");
    let read = f.manager.extension_config("depot").unwrap();
    assert_eq!(
        read.value,
        json!({"host": "nas", "port": 8080, "extra": true})
    );
    let stored = f.manager.store.extension_config("Depot").unwrap().unwrap();
    assert!(!stored.to_string().contains(SECRET));
}

#[test]
fn an_invalid_config_names_its_paths_and_stores_nothing() {
    let f = fixture(Some(schema()));
    let refused = f
        .manager
        .set_extension_config("Depot", &json!({"port": 70000}))
        .unwrap_err();
    let ExtensionError::InvalidConfig { problems, .. } = &refused else {
        panic!("{refused:?}");
    };
    assert!(
        problems.contains(&"/host: is required".to_owned()),
        "{problems:?}"
    );
    let message = refused.to_string();
    assert!(
        message.contains("/port: must be at most 65535"),
        "{message}"
    );
    let not_object = f.manager.set_extension_config("Depot", &json!([]));
    assert!(matches!(
        not_object,
        Err(ExtensionError::InvalidConfig { .. })
    ));
    assert_eq!(f.manager.store.extension_config("Depot").unwrap(), None);
}

#[test]
fn without_a_schema_there_is_no_config() {
    let f = fixture(None);
    let config = f.manager.extension_config("Depot").unwrap();
    assert_eq!((config.schema, config.value), (None, json!({})));
    let refused = f.manager.set_extension_config("Depot", &json!({}));
    assert!(matches!(refused, Err(ExtensionError::NoConfig(id)) if id == "Depot"));
    let missing = f.manager.extension_config("nope");
    assert!(matches!(missing, Err(ExtensionError::NotFound(_))));
    let missing = f.manager.set_extension_config("nope", &json!({}));
    assert!(matches!(missing, Err(ExtensionError::NotFound(_))));
}

#[tokio::test]
async fn a_sidecar_start_gets_its_config_file() {
    let f = fixture(Some(schema()));
    f.enable("Depot");
    let data_dir = f.dir.path().join("data/extension-data/depot");
    fs::create_dir_all(&data_dir).unwrap();
    fs::write(data_dir.join("config.json"), b"mine").unwrap();
    let given = json!({"host": "nas", "token": SECRET});
    f.manager.set_extension_config("Depot", &given).unwrap();
    let runner = Arc::new(CountingRunner::default());
    let connectivity = watch::Sender::new(ConnectivityState::default());
    let host = SidecarHost::new(
        Arc::clone(&f.manager),
        runner.clone(),
        f.dir.path().join("data"),
        connectivity.subscribe(),
        SidecarConfig::default(),
    );
    let (_sender, cancel) = CancelSignal::new();
    let context = AcquisitionContext {
        job_id: uuid::Uuid::new_v4(),
        canonical_id: CanonicalId::steam(70),
        title: "Game".into(),
        staging_dir: f.dir.path().join("staging"),
        driver_state: None,
        attempt: 1,
        existing_install_dir: None,
        installed_version: None,
        progress: ProgressReporter::default(),
        cancel,
    };
    let _ = host.run_acquire(KEY, context).await;

    let spec = runner.0.lock().unwrap()[0].clone();
    let (_, path) = spec
        .env
        .iter()
        .find(|(name, _)| name == "LAPIS_EXTENSION_CONFIG")
        .unwrap();
    let expected = std::path::absolute(f.dir.path().join("data/extension-data/depot")).unwrap();
    assert_eq!(
        std::path::Path::new(path),
        expected.join(".lapis/extension-config.json")
    );
    let text = fs::read_to_string(path).unwrap();
    assert!(!text.contains(SECRET), "{text}");
    let written: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(written, json!({"host": "nas", "port": 8080}));
    assert!(fs::metadata(path).unwrap().permissions().readonly());
    assert_eq!(fs::read(data_dir.join("config.json")).unwrap(), b"mine");
    let (_, secrets) = spec
        .env
        .iter()
        .find(|(name, _)| name == "LAPIS_EXTENSION_SECRETS")
        .unwrap();
    let secrets: Value = serde_json::from_str(secrets.to_str().unwrap()).unwrap();
    assert_eq!(secrets, json!({"/token": SECRET}));
}

#[test]
fn unchanged_rejected_value_passes() {
    let f = fixture(Some(schema()));
    // A value merged from a newer version that this schema rejects.
    let merged = json!({"host": "nas", "port": 70000});
    f.manager
        .store
        .set_extension_config("Depot", &merged)
        .unwrap();

    f.manager.set_extension_config("Depot", &merged).unwrap();
    let kept = f.manager.store.extension_config("Depot").unwrap();
    assert_eq!(kept, Some(merged));

    let changed = json!({"host": "nas", "port": 70001});
    let refused = f.manager.set_extension_config("Depot", &changed);
    assert!(matches!(refused, Err(ExtensionError::InvalidConfig { .. })));
}

#[test]
fn invalid_config_has_paths() {
    let f = fixture(Some(schema()));
    let refused = f
        .manager
        .set_extension_config("Depot", &json!({"port": 70000}))
        .unwrap_err();
    let ExtensionError::InvalidConfig { paths, .. } = &refused else {
        panic!("{refused:?}");
    };
    assert_eq!(paths, &["/host".to_owned(), "/port".to_owned()]);
}
