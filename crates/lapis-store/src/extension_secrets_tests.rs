use crate::Store;

#[test]
fn pointers_are_kept_per_extension_in_any_case() {
    let store = Store::open_in_memory().unwrap();
    assert!(store.secret_pointers("depot").unwrap().is_empty());

    store.record_secret_pointer("Depot", "/b").unwrap();
    store.record_secret_pointer("depot", "/a").unwrap();
    store.record_secret_pointer("DEPOT", "/a").unwrap();
    store.record_secret_pointer("other", "/a").unwrap();
    assert_eq!(store.secret_pointers("depot").unwrap(), ["/a", "/b"]);

    store.forget_secret_pointer("DePoT", "/a").unwrap();
    assert_eq!(store.secret_pointers("Depot").unwrap(), ["/b"]);

    store.forget_secret_pointers("depot").unwrap();
    assert!(store.secret_pointers("depot").unwrap().is_empty());
    assert_eq!(store.secret_pointers("other").unwrap(), ["/a"]);
}
