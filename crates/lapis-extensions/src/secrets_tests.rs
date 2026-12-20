use std::sync::Arc;

use lapis_domain::{CanonicalId, ConnectivityState, ExtensionKind};
use lapis_transfers::{AcquisitionContext, CancelSignal, ProgressReporter};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::test_support::{CountingRunner, Fixture, install, manifest};
use crate::{
    ExtensionError, SECRET_STORE_UNAVAILABLE, SECRETS_VARIABLE, SecretStore, SidecarConfig,
    SidecarHost,
};

const FILES: &[(&str, &[u8])] = &[("bin/tool.exe", b"program")];
const KEY: &str = "acquisition:depot";
const SERVICE: &str = "lapis-extension/depot";
const SECRET: &str = "hunter2-very-secret";

fn schema() -> Value {
    json!({"type": "object", "properties": {
        "host": {"type": "string"},
        "webApiKey": {"type": "string", "format": "secret", "minLength": 4},
        "a": {"type": "object", "properties": {
            "b": {"type": "string", "format": "secret", "pattern": "^[a-z0-9-]+$"}
        }}
    }})
}

fn fixture(schema: Option<Value>) -> Fixture {
    let mut depot = manifest("Depot", ExtensionKind::Acquisition, FILES);
    depot.provides = vec![KEY.into()];
    depot.entry_points = vec!["bin/tool.exe".into()];
    depot.config_schema = schema;
    let fixture = Fixture::new();
    install(&fixture.root, &depot, FILES);
    fixture.reload();
    fixture
}

fn stored(f: &Fixture, account: &str) -> Option<String> {
    f.secrets.get(SERVICE, account).unwrap()
}

fn row(f: &Fixture) -> Option<Value> {
    f.manager.store.extension_config("Depot").unwrap()
}

fn warnings(f: &Fixture) -> Vec<String> {
    let notes = f.notices.0.lock().unwrap();
    assert!(
        notes
            .iter()
            .all(|(id, code, _)| { id == "Depot" && code == SECRET_STORE_UNAVAILABLE })
    );
    notes
        .iter()
        .map(|(_, _, message)| message.clone())
        .collect()
}

/// Starts the sidecar once and returns its `LAPIS_EXTENSION_SECRETS`.
async fn start(f: &Fixture) -> Option<Value> {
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
    let spec = runner
        .0
        .lock()
        .unwrap()
        .first()
        .cloned()
        .expect("it started");
    let found = spec.env.iter().find(|(name, _)| name == SECRETS_VARIABLE);
    found.map(|(_, value)| serde_json::from_str(value.to_str().unwrap()).unwrap())
}

#[test]
fn strings_set_nulls_clear_and_absent_secrets_stay() {
    let f = fixture(Some(schema()));
    let given = json!({"host": "nas", "webApiKey": SECRET, "a": {"b": "nested-1"}});
    f.manager.set_extension_config("depot", &given).unwrap();
    assert_eq!(stored(&f, "/webApiKey").as_deref(), Some(SECRET));
    assert_eq!(stored(&f, "/a/b").as_deref(), Some("nested-1"));
    assert_eq!(row(&f), Some(json!({"host": "nas", "a": {}})));
    assert!(!row(&f).unwrap().to_string().contains(SECRET));

    let config = f.manager.extension_config("Depot").unwrap();
    assert_eq!(config.secrets_set, ["/a/b", "/webApiKey"]);
    assert!(config.secret_store_available);
    assert!(!config.value.to_string().contains(SECRET));

    f.manager
        .set_extension_config("Depot", &json!({"host": "pc", "a": {"b": null}}))
        .unwrap();
    assert_eq!(stored(&f, "/webApiKey").as_deref(), Some(SECRET));
    assert_eq!(stored(&f, "/a/b"), None);
    let config = f.manager.extension_config("Depot").unwrap();
    assert_eq!(config.secrets_set, ["/webApiKey"]);
}

#[test]
fn an_invalid_secret_changes_nothing() {
    let f = fixture(Some(schema()));
    f.manager
        .set_extension_config("Depot", &json!({"host": "nas", "webApiKey": SECRET}))
        .unwrap();
    let bad = [
        json!({"host": "pc", "webApiKey": "abc"}),
        json!({"host": "pc", "a": {"b": "NOT VALID"}}),
        json!({"host": "pc", "webApiKey": 5}),
        json!({"host": "pc", "webApiKey": ["x"]}),
    ];
    for value in bad {
        let refused = f.manager.set_extension_config("Depot", &value).unwrap_err();
        assert!(
            matches!(refused, ExtensionError::InvalidConfig { .. }),
            "{refused}"
        );
        assert!(!refused.to_string().contains("NOT VALID"));
        assert_eq!(stored(&f, "/webApiKey").as_deref(), Some(SECRET));
        assert_eq!(stored(&f, "/a/b"), None);
        assert_eq!(row(&f), Some(json!({"host": "nas"})));
    }
}

#[tokio::test]
async fn starts_get_the_stored_secrets_only() {
    let f = fixture(Some(schema()));
    f.enable("Depot");
    assert_eq!(start(&f).await, None);
    f.manager
        .set_extension_config("Depot", &json!({"webApiKey": SECRET}))
        .unwrap();
    assert_eq!(start(&f).await, Some(json!({"/webApiKey": SECRET})));
}

#[test]
fn an_unavailable_keychain_refuses_only_secret_changes() {
    let f = fixture(Some(schema()));
    f.manager
        .set_extension_config("Depot", &json!({"host": "nas", "webApiKey": SECRET}))
        .unwrap();
    f.secrets.set_unavailable(true);

    for value in [json!({"webApiKey": "other"}), json!({"webApiKey": null})] {
        let refused = f.manager.set_extension_config("Depot", &value).unwrap_err();
        assert!(matches!(refused, ExtensionError::SecretStoreUnavailable(_)));
        assert_eq!(row(&f), Some(json!({"host": "nas"})));
    }
    f.manager
        .set_extension_config("Depot", &json!({"host": "pc"}))
        .unwrap();
    assert_eq!(row(&f), Some(json!({"host": "pc"})));

    let config = f.manager.extension_config("Depot").unwrap();
    assert!(config.secrets_set.is_empty());
    assert!(!config.secret_store_available);
    assert_eq!(config.value, json!({"host": "pc"}));

    f.secrets.set_unavailable(false);
    assert_eq!(stored(&f, "/webApiKey").as_deref(), Some(SECRET));
}

#[tokio::test]
async fn an_unavailable_keychain_starts_without_secrets_and_warns_once() {
    let f = fixture(Some(schema()));
    f.enable("Depot");
    f.manager
        .set_extension_config("Depot", &json!({"webApiKey": SECRET}))
        .unwrap();
    f.secrets.set_unavailable(true);

    assert_eq!(start(&f).await, None);
    assert_eq!(start(&f).await, None);
    let warned = warnings(&f);
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("Depot") && !warned[0].contains(SECRET));
}

#[tokio::test]
async fn without_secret_fields_the_keychain_is_never_called() {
    let schema = json!({"type": "object", "properties": {"host": {"type": "string"}}});
    let f = fixture(Some(schema));
    f.enable("Depot");
    f.secrets.set_unavailable(true);

    f.manager
        .set_extension_config("Depot", &json!({"host": "nas"}))
        .unwrap();
    let config = f.manager.extension_config("Depot").unwrap();
    assert!(config.secrets_set.is_empty() && config.secret_store_available);
    assert_eq!(start(&f).await, None);
    assert!(warnings(&f).is_empty());
}
