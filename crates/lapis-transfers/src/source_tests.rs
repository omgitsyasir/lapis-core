use std::sync::{Arc, Mutex};

use lapis_domain::TransferState;
use lapis_store::{EngineLock, Enqueued, Store};

use super::*;
use crate::test_support::until;
use crate::{
    AcquisitionContext, Delivery, ManagerError, ProviderFuture, TransferConfig, TransferManager,
    TransferRequest,
};

/// Serves `key`, delivering one file.
#[derive(Debug)]
struct Named(&'static str);

impl AcquisitionProvider for Named {
    fn key(&self) -> &str {
        self.0
    }

    fn acquire(&self, context: AcquisitionContext) -> ProviderFuture<'_> {
        Box::pin(async move {
            std::fs::write(context.staging_dir.join("game.exe"), "v1").unwrap();
            Ok(Delivery::default())
        })
    }
}

/// A source whose one provider can be switched on and off.
#[derive(Debug, Default)]
struct Switch(Mutex<Option<Arc<dyn AcquisitionProvider>>>);

impl Switch {
    fn set(&self, provider: Option<Arc<dyn AcquisitionProvider>>) {
        *self.0.lock().unwrap() = provider;
    }
}

impl ProviderSource for Switch {
    fn find(&self, _driver_key: &str) -> Option<Arc<dyn AcquisitionProvider>> {
        self.0.lock().unwrap().clone()
    }
}

fn provider(key: &'static str) -> Arc<dyn AcquisitionProvider> {
    Arc::new(Named(key))
}

fn found(source: &dyn ProviderSource, key: &str) -> Option<String> {
    source.find(key).map(|p| p.key().to_owned())
}

#[test]
fn the_exact_key_beats_the_family() {
    let source = StaticProviders::new(vec![provider("depot"), provider("depot.steam")]);
    assert_eq!(
        found(&source, "depot.steam").as_deref(),
        Some("depot.steam")
    );
    assert_eq!(found(&source, "depot.gog").as_deref(), Some("depot"));
    assert_eq!(found(&source, "depot").as_deref(), Some("depot"));
    assert_eq!(found(&source, "torrent.x"), None);
    assert_eq!(found(&source, "depots"), None);
}

#[test]
fn the_first_layer_with_a_provider_wins() {
    let builtin = Arc::new(StaticProviders::new(vec![provider("depot")]));
    let extensions = Arc::new(StaticProviders::new(vec![
        provider("depot.steam"),
        provider("torrent"),
    ]));
    let layered = LayeredProviders(vec![builtin, extensions]);
    // Even a family match in an earlier layer beats an exact one later.
    assert_eq!(found(&layered, "depot.steam").as_deref(), Some("depot"));
    assert_eq!(found(&layered, "torrent").as_deref(), Some("torrent"));
    assert_eq!(found(&layered, "other"), None);
}

#[tokio::test]
async fn a_provider_switched_on_or_off_is_noticed_without_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open_in_memory().unwrap());
    let lock = EngineLock::acquire(dir.path()).unwrap();
    let switch = Arc::new(Switch::default());
    let config = TransferConfig {
        max_concurrent: 1,
        ..Default::default()
    };
    let (manager, _) = TransferManager::open(store, switch.clone(), config, &lock)
        .await
        .unwrap();
    let request = |app_id: u64| TransferRequest {
        canonical_id: lapis_domain::CanonicalId::steam(app_id),
        title: "Game".to_owned(),
        source: lapis_domain::GameSource::new(
            lapis_domain::GameSourceKind::Depot,
            "fake",
            app_id.to_string(),
        ),
        driver_key: "fake".to_owned(),
        kind: lapis_domain::TransferKind::Depot,
        destination: dir.path().join(app_id.to_string()),
        expected_tree_hash: None,
        driver_state: None,
        metadata: Default::default(),
    };

    assert!(matches!(
        manager.enqueue(request(1)).await,
        Err(ManagerError::UnknownProvider(_))
    ));

    switch.set(Some(provider("fake")));
    let Enqueued::Created(job) = manager.enqueue(request(1)).await.unwrap() else {
        panic!("not created");
    };
    let job = manager.wait(job.id).await.unwrap();
    assert_eq!(job.state, TransferState::Completed);

    // Holds the only slot, so the next job hasn't looked for a provider when it goes.
    let (gate, open) = tokio::sync::watch::channel(false);
    switch.set(Some(Arc::new(Gated(open))));
    let Enqueued::Created(first) = manager.enqueue(request(2)).await.unwrap() else {
        panic!("not created");
    };
    until(|| gate.receiver_count() > 1).await;
    let Enqueued::Created(second) = manager.enqueue(request(3)).await.unwrap() else {
        panic!("not created");
    };
    switch.set(None);
    gate.send_replace(true);
    manager.wait(first.id).await.unwrap();

    let failed = manager.wait(second.id).await.unwrap();
    assert_eq!(failed.state, TransferState::Failed);
    let error = failed.error.unwrap();
    assert_eq!(error.code, "provider.missing");
    assert!(error.retryable);

    switch.set(Some(provider("fake")));
    manager.resume(second.id).await.unwrap();
    let resumed = manager.wait(second.id).await.unwrap();
    assert_eq!(resumed.state, TransferState::Completed);
}

/// Delivers once its gate opens. Each running call holds one more receiver.
#[derive(Debug)]
struct Gated(tokio::sync::watch::Receiver<bool>);

impl AcquisitionProvider for Gated {
    fn key(&self) -> &str {
        "fake"
    }

    fn acquire(&self, context: AcquisitionContext) -> ProviderFuture<'_> {
        let mut open = self.0.clone();
        Box::pin(async move {
            open.wait_for(|open| *open).await.unwrap();
            std::fs::write(context.staging_dir.join("game.exe"), "v1").unwrap();
            Ok(Delivery::default())
        })
    }
}
