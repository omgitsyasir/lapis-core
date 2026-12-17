//! Engines with a keychain of their own, for the identity tests.

use std::sync::Arc;

use super::keys::SERVICE;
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

    pub(crate) async fn build(
        prepare: impl FnOnce(&Bed),
        edit: impl FnOnce(&mut EngineConfig),
    ) -> Self {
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

    /// Every entry of the keychain's identity service.
    pub(crate) fn entries(&self) -> Vec<String> {
        self.secrets.list(SERVICE).unwrap().unwrap()
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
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
