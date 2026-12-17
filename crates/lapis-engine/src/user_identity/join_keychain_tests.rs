//! A keychain that refuses to delete the one-time join key does not fail a finished join.

use std::sync::Arc;

use lapis_extensions::{MemorySecretStore, SecretStore, SecretStoreError};

use super::join_api_tests::typed;
use super::test_support::{Dev, carry};
use crate::test_support::until;
use crate::{EngineEvent, IdentityState, IdentityStateKind};

/// A keychain that keeps every `join/` entry: deleting one fails.
#[derive(Debug, Default)]
struct KeepsJoinKeys(MemorySecretStore);

impl SecretStore for KeepsJoinKeys {
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, SecretStoreError> {
        self.0.get(service, account)
    }

    fn set(&self, service: &str, account: &str, secret: &str) -> Result<(), SecretStoreError> {
        self.0.set(service, account, secret)
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), SecretStoreError> {
        if account.starts_with("join/") {
            return Err(SecretStoreError::Unavailable("refused".into()));
        }
        self.0.delete(service, account)
    }

    fn list(&self, service: &str) -> Result<Option<Vec<String>>, SecretStoreError> {
        self.0.list(service)
    }
}

#[tokio::test]
async fn a_keychain_that_refuses_the_delete_does_not_fail_the_join() {
    let a = Dev::new().await;
    a.engine.create_identity().await.unwrap();
    let b = Dev::with(|config| config.secret_store = Arc::new(KeepsJoinKeys::default())).await;
    let mut events = b.engine.subscribe();

    let request = b.engine.begin_join().await.unwrap();
    carry(&b.engine, &a.engine).await;
    a.engine
        .approve_join(&request.request_id, &typed(&request.code))
        .await
        .unwrap();
    carry(&a.engine, &b.engine).await;

    // The join finishes on its own, and its events are sent.
    let seen = until(&mut events, |e| {
        *e == EngineEvent::IdentityChanged {
            state: IdentityStateKind::Ready,
        }
    })
    .await;
    assert!(!seen.is_empty());
    until(&mut events, |e| *e == EngineEvent::DevicesChanged).await;
    assert!(matches!(
        b.engine.identity().await.unwrap(),
        IdentityState::Ready { .. }
    ));
}
