use std::sync::Arc;

use crate::user_identity::keys::{SERVICE, USER_KEY_ACCOUNT};
use crate::user_identity::test_support::Dev;
use crate::{IdentityState, MemorySecretStore, SecretStore};

fn account(dev: &Dev) -> String {
    format!("{USER_KEY_ACCOUNT}/{}", dev.id)
}

fn held(secrets: &MemorySecretStore, account: &str) -> Option<String> {
    secrets.get(SERVICE, account).unwrap()
}

/// A second data directory of the same OS user: the same keychain.
async fn beside(keychain: &Arc<MemorySecretStore>) -> Dev {
    let shared = keychain.clone();
    let mut dev = Dev::with(move |config| config.secret_store = shared).await;
    dev.secrets = keychain.clone();
    dev
}

/// Puts `dev`'s key where 0.1.0-beta.11 kept it.
fn as_released(dev: &Dev) -> String {
    let key = held(&dev.secrets, &account(dev)).unwrap();
    dev.secrets.set(SERVICE, USER_KEY_ACCOUNT, &key).unwrap();
    dev.secrets.delete(SERVICE, &account(dev)).unwrap();
    key
}

#[tokio::test]
async fn an_existing_install_still_finds_the_released_entry() {
    let dev = Dev::new().await;
    let state = dev.engine.create_identity().await.unwrap();
    as_released(&dev);
    assert_eq!(dev.engine.identity().await.unwrap(), state);
    assert_eq!(
        dev.engine.create_identity().await.unwrap_err().code,
        "identity.exists"
    );
}

#[tokio::test]
async fn a_second_data_dir_neither_takes_nor_overwrites_the_first_key() {
    let first = Dev::new().await;
    let mine = first.engine.create_identity().await.unwrap();
    let released = as_released(&first);

    let second = beside(&first.secrets).await;
    assert_eq!(second.engine.identity().await.unwrap(), IdentityState::None);
    let theirs = second.engine.create_identity().await.unwrap();

    assert_ne!(theirs, mine);
    assert_eq!(held(&first.secrets, USER_KEY_ACCOUNT), Some(released));
    assert!(held(&first.secrets, &account(&second)).is_some());
    assert_eq!(first.engine.identity().await.unwrap(), mine);
}

#[tokio::test]
async fn a_recorded_identity_without_its_key_is_not_replaced() {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    let store = dev.engine.shared().store.clone();
    let before = store.ops_since(0, 100).unwrap().len();
    dev.secrets.delete(SERVICE, &account(&dev)).unwrap();

    let error = dev.engine.create_identity().await.unwrap_err();
    assert_eq!(error.code, "identity.keyMissing");
    assert_eq!(store.ops_since(0, 100).unwrap().len(), before);
    assert!(dev.entries().is_empty());

    // Nor by another key that turns up in the released entry.
    let other = beside(&dev.secrets).await;
    other.engine.create_identity().await.unwrap();
    as_released(&other);
    let error = dev.engine.create_identity().await.unwrap_err();
    assert_eq!(error.code, "identity.keyMissing");
}
