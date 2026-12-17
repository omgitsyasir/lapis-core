//! `rotate_user_key`: one write makes the rotation, the promotion is last and is repaired when
//! it did not happen, and the other devices and old kits lose the replaced key.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lapis_domain::OpKind;
use lapis_extensions::{MemorySecretStore, SecretStore, SecretStoreError};

use crate::ProfileInput;
use crate::user_identity::IdentityState;
use crate::user_identity::keys::{SERVICE, USER_KEY_ACCOUNT, USER_KEY_NEXT_ACCOUNT, load_user_key};
use crate::user_identity::rotation::verified_rotations;
use crate::user_identity::test_support::{Dev, PASSPHRASE, carry, exchange, pair};
use crate::user_identity::view::IdentityView;
use crate::{LapisEngine, test_support::Bed};

/// A keychain that can be told to refuse writing one account.
#[derive(Debug, Default)]
struct Flaky {
    inner: MemorySecretStore,
    refuse_next: AtomicBool,
    refuse_user_key: AtomicBool,
}

impl SecretStore for Flaky {
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, SecretStoreError> {
        self.inner.get(service, account)
    }

    fn set(&self, service: &str, account: &str, secret: &str) -> Result<(), SecretStoreError> {
        let refused = (account == USER_KEY_NEXT_ACCOUNT && self.refuse_next.load(Ordering::SeqCst))
            || (account == USER_KEY_ACCOUNT && self.refuse_user_key.load(Ordering::SeqCst));
        if refused {
            return Err(SecretStoreError::Unavailable("refused".into()));
        }
        self.inner.set(service, account, secret)
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), SecretStoreError> {
        self.inner.delete(service, account)
    }

    fn list(&self, service: &str) -> Result<Option<Vec<String>>, SecretStoreError> {
        self.inner.list(service)
    }
}

fn named(name: &str) -> ProfileInput {
    ProfileInput {
        display_name: name.to_owned(),
        ..ProfileInput::default()
    }
}

fn view(dev: &Dev) -> IdentityView {
    let inner = dev.engine.shared();
    IdentityView::load(&inner.store, &*dev.secrets)
        .unwrap()
        .unwrap()
}

fn user_id(state: IdentityState) -> String {
    match state {
        IdentityState::Ready { user_id, .. } => user_id.to_string(),
        IdentityState::None => String::new(),
    }
}

fn identity_ops(dev: &Dev) -> usize {
    let store = &dev.engine.shared().store;
    let kinds = lapis_domain::Dataset::Identity.kinds();
    kinds
        .iter()
        .map(|kind| store.identity_all_versions(*kind).unwrap().len())
        .sum()
}

#[tokio::test]
async fn a_rotation_gives_a_new_identity_that_carries_the_profile_over() {
    let dev = Dev::new().await;
    let old = user_id(dev.engine.create_identity().await.unwrap());
    dev.engine.set_profile(named("Ada")).await.unwrap();
    let was = load_user_key(&*dev.secrets).unwrap().unwrap();

    let state = dev.engine.rotate_user_key().await.unwrap();
    let new = user_id(state);
    assert!(!new.is_empty());
    assert_ne!(new, old);
    assert_eq!(user_id(dev.engine.identity().await.unwrap()), new);

    // The keychain holds the new key only.
    let now = load_user_key(&*dev.secrets).unwrap().unwrap();
    assert_eq!(now.user_id().to_string(), new);
    assert_ne!(now.public(), was.public());
    assert!(
        dev.secrets
            .get(SERVICE, USER_KEY_NEXT_ACCOUNT)
            .unwrap()
            .is_none()
    );

    // The rotation verifies with both keys, and this device is certified under the new one.
    let inner = dev.engine.shared();
    let live = view(&dev);
    assert!(live.live_certificate(&dev.id).is_some());
    assert_eq!(live.user_id.to_string(), new);
    assert_eq!(live.skipped, 0);
    let keys = [(was.record(0), was.public()), (now.record(0), now.public())];
    let rotations = verified_rotations(&inner.store, &keys).unwrap().statements;
    assert_eq!(rotations.len(), 1);
    assert_eq!(rotations[0].payload.old_user_id.to_string(), old);
    assert_eq!(rotations[0].payload.new_user_id.to_string(), new);

    // The profile is the user's, under the new key.
    let mine = dev.engine.my_documents().await.unwrap();
    assert_eq!(mine.profile.unwrap().display_name, "Ada");
    let settings = inner
        .store
        .identity_op_versions(OpKind::IdentitySettings, &new)
        .unwrap();
    assert_eq!(settings.len(), 1);
}

#[tokio::test]
async fn a_keychain_that_refuses_writes_nothing() {
    let flaky = Arc::new(Flaky::default());
    let dev = Dev::with(|config| config.secret_store = flaky.clone()).await;
    dev.engine.create_identity().await.unwrap();
    dev.engine.set_profile(named("Ada")).await.unwrap();
    let held = identity_ops(&dev);
    flaky.refuse_next.store(true, Ordering::SeqCst);

    let error = dev.engine.rotate_user_key().await.unwrap_err();
    assert_eq!(error.code, "identity.keychain");
    assert_eq!(identity_ops(&dev), held);
    assert!(matches!(
        dev.engine.identity().await.unwrap(),
        IdentityState::Ready { .. }
    ));
}

#[tokio::test]
async fn a_promotion_that_failed_is_repaired_at_the_next_open() {
    let flaky = Arc::new(Flaky::default());
    let dev = Dev::with(|config| config.secret_store = flaky.clone()).await;
    let old = user_id(dev.engine.create_identity().await.unwrap());
    flaky.refuse_user_key.store(true, Ordering::SeqCst);

    let error = dev.engine.rotate_user_key().await.unwrap_err();
    assert_eq!(error.code, "identity.keychain");
    // The rotation is written, the key is still the old one: this device is not ready.
    assert_eq!(dev.engine.identity().await.unwrap(), IdentityState::None);
    assert!(flaky.get(SERVICE, USER_KEY_NEXT_ACCOUNT).unwrap().is_some());

    flaky.refuse_user_key.store(false, Ordering::SeqCst);
    let Dev { bed, engine, .. } = dev;
    engine.shutdown().await;
    let again = reopen(&bed, &flaky).await;
    let new = user_id(again.identity().await.unwrap());
    assert!(!new.is_empty());
    assert_ne!(new, old);
    assert!(flaky.get(SERVICE, USER_KEY_NEXT_ACCOUNT).unwrap().is_none());
    again.shutdown().await;
}

async fn reopen(bed: &Bed, keychain: &Arc<Flaky>) -> LapisEngine {
    let mut config = bed.config();
    config.secret_store = keychain.clone();
    LapisEngine::open(config).await.unwrap().0
}

#[tokio::test]
async fn another_device_loses_the_old_key_and_joins_again() {
    let (a, b) = pair().await;
    a.engine.set_profile(named("Ada")).await.unwrap();
    exchange(&a.engine, &b.engine).await;
    let new = user_id(a.engine.rotate_user_key().await.unwrap());
    carry(&a.engine, &b.engine).await;

    // B held the old key: it is gone, and the call says why.
    assert_eq!(b.engine.identity().await.unwrap(), IdentityState::None);
    assert!(!b.has_key());
    let error = b.engine.my_documents().await.unwrap_err();
    assert_eq!(error.code, "identity.revoked");
    assert_eq!(
        view(&b).skipped,
        0,
        "the old ops are not reported as skipped"
    );

    // B joins through A, which holds the new key.
    let request = b.engine.begin_join().await.unwrap();
    carry(&b.engine, &a.engine).await;
    a.engine
        .approve_join(&request.request_id, &request.code)
        .await
        .unwrap();
    carry(&a.engine, &b.engine).await;
    assert_eq!(user_id(b.engine.identity().await.unwrap()), new);
    assert_eq!(view(&b).skipped, 0);
    exchange(&a.engine, &b.engine).await;
    let mine = b.engine.my_documents().await.unwrap();
    assert_eq!(mine.profile.unwrap().display_name, "Ada");
    assert_eq!(view(&a).live_devices().len(), 2);
}

#[tokio::test]
async fn an_old_recovery_kit_does_not_work_silently() {
    let a = Dev::new().await;
    a.engine.create_identity().await.unwrap();
    let kit = a
        .engine
        .export_recovery_kit(PASSPHRASE.into())
        .await
        .unwrap();
    a.engine.rotate_user_key().await.unwrap();

    let c = Dev::new().await;
    let state = c
        .engine
        .restore_identity(kit.text, PASSPHRASE.into())
        .await
        .unwrap();
    assert!(matches!(state, IdentityState::Ready { .. }));
    carry(&a.engine, &c.engine).await;
    assert_eq!(c.engine.identity().await.unwrap(), IdentityState::None);
    assert_eq!(
        c.engine.my_documents().await.unwrap_err().code,
        "identity.revoked"
    );
}
