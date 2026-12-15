use keyring::Error;

use super::*;
use crate::secret_keyring::missing;

const SERVICE: &str = "lapis-extension/demo";

#[test]
fn memory_store_round_trips() {
    let store = MemorySecretStore::default();
    assert_eq!(store.get(SERVICE, "/key"), Ok(None));
    store.set(SERVICE, "/key", "one").unwrap();
    store.set(SERVICE, "/a/b", "two").unwrap();
    store.set("lapis-extension/other", "/key", "three").unwrap();
    assert_eq!(store.get(SERVICE, "/key"), Ok(Some("one".to_owned())));
    assert_eq!(
        store.list(SERVICE),
        Ok(Some(vec!["/a/b".to_owned(), "/key".to_owned()]))
    );

    store.delete(SERVICE, "/key").unwrap();
    assert_eq!(store.get(SERVICE, "/key"), Ok(None));
    assert_eq!(store.delete(SERVICE, "/missing"), Ok(()));
    assert_eq!(store.list(SERVICE), Ok(Some(vec!["/a/b".to_owned()])));
}

#[test]
fn an_unavailable_memory_store_refuses_every_call() {
    let store = MemorySecretStore::default();
    store.set(SERVICE, "/key", "one").unwrap();
    store.set_unavailable(true);
    let unavailable = |r: Result<(), SecretStoreError>| {
        assert!(matches!(r, Err(SecretStoreError::Unavailable(_))));
    };
    unavailable(store.get(SERVICE, "/key").map(drop));
    unavailable(store.set(SERVICE, "/key", "two"));
    unavailable(store.delete(SERVICE, "/key"));
    unavailable(store.list(SERVICE).map(drop));

    store.set_unavailable(false);
    assert_eq!(store.get(SERVICE, "/key"), Ok(Some("one".to_owned())));
}

#[test]
fn memory_store_debug_hides_secrets() {
    let store = MemorySecretStore::default();
    store.set(SERVICE, "/key", "hunter2").unwrap();
    assert!(!format!("{store:?}").contains("hunter2"));
}

#[test]
fn no_store_refuses_everything() {
    let store = NoSecretStore;
    assert!(store.get(SERVICE, "/key").is_err());
    assert!(store.set(SERVICE, "/key", "x").is_err());
    assert!(store.delete(SERVICE, "/key").is_err());
    assert!(store.list(SERVICE).is_err());
}

#[test]
fn keyring_no_entry_is_a_missing_entry() {
    assert_eq!(missing(Error::NoEntry), Ok(()));
}

#[test]
fn every_other_keyring_error_is_unavailable() {
    let errors = [
        Error::NoDefaultStore,
        Error::NoStorageAccess("locked".into()),
        Error::PlatformFailure("dbus".into()),
        Error::BadEncoding(b"not-shown".to_vec()),
    ];
    for error in errors {
        let Err(SecretStoreError::Unavailable(message)) = missing(error) else {
            panic!("not unavailable");
        };
        assert!(!message.contains("not-shown"));
    }
}
