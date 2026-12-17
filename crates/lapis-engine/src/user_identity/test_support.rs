//! Engines with a keychain of their own, for the identity tests.

use std::sync::Arc;

use lapis_domain::VersionVector;

use super::keys::{SERVICE, USER_KEY_ACCOUNT};
use crate::test_support::Bed;
use crate::{EngineConfig, LapisEngine, MemorySecretStore, SecretStore};

/// One device: its data folder, its engine and its keychain.
pub(crate) struct Dev {
    pub bed: Bed,
    pub engine: LapisEngine,
    pub secrets: Arc<MemorySecretStore>,
    pub id: String,
}

impl Dev {
    pub(crate) async fn new() -> Self {
        Self::with(|_| {}).await
    }

    /// A device whose configuration `edit` changes first (its clock, for one).
    pub(crate) async fn with(edit: impl FnOnce(&mut EngineConfig)) -> Self {
        Self::build(|_| {}, edit).await
    }

    /// A device whose data folder `prepare` fills (games, say) before the engine opens.
    pub(crate) async fn seeded(prepare: impl FnOnce(&Bed)) -> Self {
        Self::build(prepare, |_| {}).await
    }

    async fn build(prepare: impl FnOnce(&Bed), edit: impl FnOnce(&mut EngineConfig)) -> Self {
        let bed = Bed::new();
        prepare(&bed);
        let secrets = Arc::new(MemorySecretStore::default());
        let mut config = bed.config();
        config.secret_store = secrets.clone();
        edit(&mut config);
        let (engine, report) = LapisEngine::open(config).await.unwrap();
        Self {
            bed,
            engine,
            secrets,
            id: report.device_id,
        }
    }

    /// Whether the keychain holds the user key.
    pub(crate) fn has_key(&self) -> bool {
        self.secrets
            .get(SERVICE, USER_KEY_ACCOUNT)
            .unwrap()
            .is_some()
    }

    /// Every entry of the keychain's identity service.
    pub(crate) fn entries(&self) -> Vec<String> {
        self.secrets.list(SERVICE).unwrap().unwrap()
    }
}

/// Everything `from` wrote, applied to `to`.
pub(crate) async fn carry(from: &LapisEngine, to: &LapisEngine) {
    let batch = from
        .export_changes(VersionVector::new(), None)
        .await
        .unwrap();
    to.apply_changes(batch).await.unwrap();
}

/// A to B and B to A, twice: whatever either wrote reaches the other.
pub(crate) async fn exchange(a: &LapisEngine, b: &LapisEngine) {
    for _ in 0..2 {
        carry(a, b).await;
        carry(b, a).await;
    }
}

pub(crate) const PASSPHRASE: &str = "correct horse battery staple";

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// A device that holds a ready identity, and a second engine restored from its kit.
pub(crate) async fn pair() -> (Dev, Dev) {
    let a = Dev::new().await;
    a.engine.create_identity().await.unwrap();
    let b = Dev::new().await;
    let kit = a
        .engine
        .export_recovery_kit(PASSPHRASE.into())
        .await
        .unwrap();
    b.engine
        .restore_identity(kit.text, PASSPHRASE.into())
        .await
        .unwrap();
    exchange(&a.engine, &b.engine).await;
    (a, b)
}

/// A clock the test moves.
#[derive(Debug)]
pub(crate) struct TestClock(std::sync::Mutex<chrono::DateTime<chrono::Utc>>);

impl TestClock {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self(std::sync::Mutex::new(chrono::Utc::now())))
    }

    pub(crate) fn now_ms(&self) -> i64 {
        self.0.lock().unwrap().timestamp_millis()
    }

    pub(crate) fn advance_ms(&self, ms: i64) {
        let mut now = self.0.lock().unwrap();
        *now += chrono::Duration::milliseconds(ms);
    }
}

impl crate::Clock for TestClock {
    fn now(&self) -> chrono::DateTime<chrono::Utc> {
        *self.0.lock().unwrap()
    }
}
