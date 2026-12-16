use lapis_domain::ExtensionKind;
use serde_json::{Value, json};

use crate::test_support::{Fixture, install, listed};
use crate::{ExtensionError, SecretStore};

const SERVICE: &str = "lapis-extension/far";
const SECRET: &str = "hunter2-very-secret";
const REMOTE: &str = "3c1d0000-0000-4000-8000-000000000001";
const OTHER: &str = "3c1d0000-0000-4000-8000-000000000002";

fn schema() -> Value {
    json!({"type": "object", "properties": {
        "bucket": {"type": "string"},
        "secretAccessKey": {"type": "string", "format": "secret"},
        "a": {"type": "object", "properties": {"token": {"type": "string", "format": "secret"}}}
    }})
}

fn fixture() -> Fixture {
    let fixture = Fixture::new();
    let far = listed("Far");
    assert_eq!(far.kind, ExtensionKind::Remote);
    install(&fixture.root, &far, crate::test_support::LISTED_FILES);
    fixture.reload();
    fixture
}

fn stored(f: &Fixture, remote: &str, pointer: &str) -> Option<String> {
    f.secrets
        .get(SERVICE, &format!("/remotes/{remote}{pointer}"))
        .unwrap()
}

fn set(key: &str, value: Option<&str>) -> lapis_domain::SecretChange {
    (key.to_owned(), value.map(str::to_owned))
}

#[test]
fn secrets_are_set_read_cleared_and_kept_when_absent() {
    let f = fixture();
    let changes = [
        set("/secretAccessKey", Some(SECRET)),
        set("/a/token", Some("t")),
    ];
    f.manager
        .apply_instance_secrets("Far", REMOTE, &changes)
        .unwrap();

    assert_eq!(
        stored(&f, REMOTE, "/secretAccessKey").as_deref(),
        Some(SECRET)
    );
    let read = f
        .manager
        .instance_secrets("Far", REMOTE, &schema())
        .unwrap();
    assert_eq!(read["/secretAccessKey"], SECRET);
    assert_eq!(read["/a/token"], "t");

    // A change that names only one leaves the other as it was; a null clears.
    f.manager
        .apply_instance_secrets("Far", REMOTE, &[set("/a/token", None)])
        .unwrap();
    let read = f
        .manager
        .instance_secrets("Far", REMOTE, &schema())
        .unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(read["/secretAccessKey"], SECRET);
    f.manager
        .apply_instance_secrets("Far", REMOTE, &[])
        .unwrap();
    assert_eq!(
        f.manager
            .instance_secrets("Far", REMOTE, &schema())
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn instances_do_not_share_secrets() {
    let f = fixture();
    f.manager
        .apply_instance_secrets("far", REMOTE, &[set("/secretAccessKey", Some("one"))])
        .unwrap();
    f.manager
        .apply_instance_secrets("far", OTHER, &[set("/secretAccessKey", Some("two"))])
        .unwrap();

    let first = f
        .manager
        .instance_secrets("Far", REMOTE, &schema())
        .unwrap();
    let second = f.manager.instance_secrets("Far", OTHER, &schema()).unwrap();
    assert_eq!(
        (
            first["/secretAccessKey"].as_str(),
            second["/secretAccessKey"].as_str()
        ),
        ("one", "two")
    );
}

#[test]
fn every_account_set_is_recorded_so_that_an_uninstall_finds_it() {
    let f = fixture();
    f.manager
        .apply_instance_secrets("far", REMOTE, &[set("/secretAccessKey", Some(SECRET))])
        .unwrap();

    let recorded = f.manager.store.secret_pointers("Far").unwrap();
    assert_eq!(recorded, [format!("/remotes/{REMOTE}/secretAccessKey")]);

    f.manager.delete_secrets("Far", Vec::new()).unwrap();
    assert_eq!(stored(&f, REMOTE, "/secretAccessKey"), None);
    assert!(f.manager.store.secret_pointers("Far").unwrap().is_empty());
}

#[test]
fn deleting_an_instance_removes_its_accounts_only() {
    let f = fixture();
    for remote in [REMOTE, OTHER] {
        let changes = [
            set("/secretAccessKey", Some(SECRET)),
            set("/a/token", Some("t")),
        ];
        f.manager
            .apply_instance_secrets("Far", remote, &changes)
            .unwrap();
    }
    // An account the schema no longer names is found through the record.
    f.secrets
        .set(SERVICE, &format!("/remotes/{REMOTE}/old"), "x")
        .unwrap();
    f.manager
        .store
        .record_secret_pointer("Far", &format!("/remotes/{REMOTE}/old"))
        .unwrap();

    f.manager
        .delete_instance_secrets("Far", REMOTE, &schema())
        .unwrap();

    assert_eq!(stored(&f, REMOTE, "/secretAccessKey"), None);
    assert_eq!(stored(&f, REMOTE, "/old"), None);
    assert_eq!(
        stored(&f, OTHER, "/secretAccessKey").as_deref(),
        Some(SECRET)
    );
    let left = f.manager.store.secret_pointers("Far").unwrap();
    assert_eq!(left.len(), 2);
    assert!(left.iter().all(|a| a.contains(OTHER)));
}

#[test]
fn the_store_is_not_called_without_a_secret_field() {
    let f = fixture();
    f.secrets.set_unavailable(true);
    let plain = json!({"type": "object", "properties": {"bucket": {"type": "string"}}});
    assert!(
        f.manager
            .instance_secrets("Far", REMOTE, &plain)
            .unwrap()
            .is_empty()
    );
    f.manager
        .delete_instance_secrets("Far", REMOTE, &plain)
        .unwrap();
}

#[test]
fn an_unavailable_store_is_reported_without_a_secret() {
    let f = fixture();
    f.secrets.set_unavailable(true);

    let set_error = f
        .manager
        .apply_instance_secrets("Far", REMOTE, &[set("/secretAccessKey", Some(SECRET))])
        .unwrap_err();
    let read_error = f
        .manager
        .instance_secrets("Far", REMOTE, &schema())
        .unwrap_err();
    let delete_error = f
        .manager
        .delete_instance_secrets("Far", REMOTE, &schema())
        .unwrap_err();

    for error in [set_error, read_error, delete_error] {
        assert!(
            matches!(error, ExtensionError::SecretStoreUnavailable(_)),
            "{error:?}"
        );
        assert!(!format!("{error:?} {error}").contains(SECRET));
    }
    assert!(f.manager.store.secret_pointers("Far").unwrap().is_empty());
}
