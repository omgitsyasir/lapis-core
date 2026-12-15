//! Extension secrets end to end, in a `MemorySecretStore` given as
//! `EngineConfig::secret_store`.

use std::fs;
use std::sync::Arc;

use lapis_domain::{DiagnosticFilter, GameState};
use lapis_extensions::MANIFEST_NAME;
use serde_json::{Value, json};

use crate::test_sidecar::{FakeSidecars, ID, VERSION, install_depot};
use crate::test_support::{Bed, until};
use crate::{EngineEvent, LapisEngine, MemorySecretStore, SecretStore};

const SECRET: &str = "hunter2-very-secret";
const SERVICE: &str = "lapis-extension/depot";
const CODE: &str = "extension.secretStoreUnavailable";

struct Setup {
    bed: Bed,
    sidecars: Arc<FakeSidecars>,
    secrets: Arc<MemorySecretStore>,
}

impl Setup {
    /// The enabled depot package, declaring a secret `/webApiKey`.
    async fn open() -> (Self, LapisEngine) {
        let bed = Bed::new();
        install_depot(&bed);
        let path = bed.path(&format!("data/extensions/{ID}/{VERSION}/{MANIFEST_NAME}"));
        let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        manifest["schemaVersion"] = json!(2);
        manifest["configSchema"] = json!({"type": "object", "properties": {
            "host": {"type": "string"},
            "webApiKey": {"type": "string", "format": "secret"}
        }});
        fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();

        let setup = Self {
            bed,
            sidecars: Arc::new(FakeSidecars::default()),
            secrets: Arc::new(MemorySecretStore::default()),
        };
        let mut config = setup.bed.config();
        config.sidecar_runner = setup.sidecars.clone();
        config.secret_store = setup.secrets.clone();
        let engine = LapisEngine::open(config).await.unwrap().0;
        engine.set_enabled(ID, true).await.unwrap();
        (setup, engine)
    }

    /// Installs game `app_id` with the depot sidecar; returns its `LAPIS_EXTENSION_SECRETS`.
    async fn start(&self, engine: &LapisEngine, app_id: u64) -> Option<Value> {
        let mut events = engine.subscribe();
        engine
            .enqueue(self.bed.transfer(app_id, "depot"))
            .await
            .unwrap();
        until(&mut events, |e| {
            matches!(
                e,
                EngineEvent::GameStateChanged {
                    state: Some(GameState::Installed),
                    ..
                }
            )
        })
        .await;
        let specs = self.sidecars.specs.lock().unwrap();
        let spec = specs.last().unwrap();
        assert!(!format!("{spec:?}").contains(SECRET));
        let found = spec
            .env
            .iter()
            .find(|(name, _)| name == "LAPIS_EXTENSION_SECRETS");
        found.map(|(_, value)| serde_json::from_str(value.to_str().unwrap()).unwrap())
    }
}

async fn warnings(engine: &LapisEngine) -> Vec<String> {
    let entries = engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    let warned = entries.into_iter().filter(|d| d.code == CODE);
    warned.map(|d| d.message).collect()
}

#[tokio::test]
async fn the_secret_store_is_used_end_to_end() {
    let (setup, engine) = Setup::open().await;
    assert_eq!(setup.start(&engine, 1).await, None);

    let mut events = engine.subscribe();
    let given = json!({"webApiKey": SECRET});
    engine.set_extension_config(ID, given).await.unwrap();
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::ExtensionConfigChanged { .. })
    })
    .await;
    assert_eq!(
        seen.last(),
        Some(&EngineEvent::ExtensionConfigChanged { id: ID.into() })
    );
    let stored = setup.secrets.get(SERVICE, "/webApiKey").unwrap();
    assert_eq!(stored.as_deref(), Some(SECRET));

    let config = engine.extension_config(ID).await.unwrap();
    assert_eq!(config.secrets_set, ["/webApiKey"]);
    let shown = serde_json::to_value(&config).unwrap();
    assert_eq!(shown["secretsSet"], json!(["/webApiKey"]));
    assert_eq!(shown["secretStoreAvailable"], json!(true));
    assert!(!shown.to_string().contains(SECRET));
    let raw = fs::read(setup.bed.path("data/records.db")).unwrap();
    assert!(!raw.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()));

    let passed = setup.start(&engine, 2).await;
    assert_eq!(passed, Some(json!({"/webApiKey": SECRET})));

    engine.uninstall_extension(ID).await.unwrap();
    assert_eq!(setup.secrets.list(SERVICE).unwrap(), Some(Vec::new()));
    assert!(setup.bed.path("data/extension-data/depot").is_dir());
    assert!(warnings(&engine).await.is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn without_a_keychain_only_secret_changes_fail() {
    let (setup, engine) = Setup::open().await;
    let given = json!({"host": "nas", "webApiKey": SECRET});
    engine.set_extension_config(ID, given).await.unwrap();
    setup.secrets.set_unavailable(true);

    for value in [json!({"webApiKey": "new"}), json!({"webApiKey": null})] {
        let refused = engine.set_extension_config(ID, value).await.unwrap_err();
        assert_eq!(refused.code, CODE);
    }
    let stored = setup.bed.store().extension_config(ID).unwrap();
    assert_eq!(stored, Some(json!({"host": "nas"})));
    engine
        .set_extension_config(ID, json!({"host": "pc"}))
        .await
        .unwrap();

    let config = engine.extension_config(ID).await.unwrap();
    let shown = serde_json::to_value(&config).unwrap();
    assert_eq!(shown["secretsSet"], json!([]));
    assert_eq!(shown["secretStoreAvailable"], json!(false));
    assert_eq!(shown["value"], json!({"host": "pc"}));
    engine.shutdown().await;
}

#[tokio::test]
async fn without_a_keychain_starts_and_uninstalls_go_on_with_a_warning() {
    let (setup, engine) = Setup::open().await;
    let given = json!({"webApiKey": SECRET});
    engine.set_extension_config(ID, given).await.unwrap();
    setup.secrets.set_unavailable(true);

    assert_eq!(setup.start(&engine, 1).await, None);
    assert_eq!(setup.start(&engine, 2).await, None);
    let warned = warnings(&engine).await;
    assert_eq!(warned.len(), 1, "once per run: {warned:?}");
    assert!(warned[0].contains(ID) && !warned[0].contains(SECRET));

    engine.uninstall_extension(ID).await.unwrap();
    assert!(engine.extensions().await.unwrap().extensions.is_empty());
    assert_eq!(warnings(&engine).await.len(), 2);
    engine.shutdown().await;
}
