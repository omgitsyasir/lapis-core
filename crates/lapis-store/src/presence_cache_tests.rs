use std::collections::BTreeMap;

use lapis_domain::{PresenceTable, PresenceText, VersionVector};

use crate::{PresenceCacheRow, Store};

fn text(value: &str, fallback: bool) -> PresenceText {
    PresenceText {
        format: "plain".into(),
        language: "de".into(),
        tokens: BTreeMap::from([("menu".to_owned(), value.to_owned())]),
        fallback: fallback.then(|| PresenceTable {
            language: "en".into(),
            tokens: BTreeMap::from([("menu".to_owned(), "Menu".to_owned())]),
        }),
        fetched_at_ms: 1_700_000_000_000,
        max_age_seconds: 600,
    }
}

fn row(text: PresenceText) -> PresenceCacheRow {
    PresenceCacheRow {
        provider: "providerA".into(),
        external_id: "Ab12".into(),
        language: "de-DE".into(),
        text,
        stored_at_ms: 42,
        max_age_seconds: 600,
    }
}

#[test]
fn a_row_round_trips_with_and_without_a_fallback_and_empty_is_kept() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(
        store.presence_text("providera", "Ab12", "de-de").unwrap(),
        None
    );
    for doc in [text("Menue", false), text("Menue", true)] {
        let mut stored = row(doc);
        stored.provider = "providera".into();
        stored.language = "de-de".into();
        store.put_presence_text(&stored).unwrap();
        assert_eq!(
            store.presence_text("providera", "Ab12", "de-de").unwrap(),
            Some(stored)
        );
    }
    let mut empty = text("", false);
    empty.tokens.clear();
    store.put_presence_text(&row(empty.clone())).unwrap();
    let read = store.presence_text("providerA", "Ab12", "de-DE").unwrap();
    assert_eq!(read.map(|r| r.text), Some(empty));
}

#[test]
fn a_second_put_replaces_the_first() {
    let store = Store::open_in_memory().unwrap();
    store.put_presence_text(&row(text("one", false))).unwrap();
    let mut second = row(text("two", true));
    second.stored_at_ms = 99;
    store.put_presence_text(&second).unwrap();

    let read = store.presence_text("providerA", "Ab12", "de-DE").unwrap();
    assert_eq!(read.as_ref().map(|r| r.stored_at_ms), Some(99));
    assert_eq!(read.map(|r| r.text), Some(second.text));
    let rows: i64 = store
        .lock()
        .query_row("SELECT count(*) FROM presence_text_cache", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 1);
}

#[test]
fn the_language_and_provider_keys_ignore_case_but_the_external_id_does_not() {
    let store = Store::open_in_memory().unwrap();
    store.put_presence_text(&row(text("x", false))).unwrap();
    assert!(
        store
            .presence_text("PROVIDERA", "Ab12", "DE-de")
            .unwrap()
            .is_some()
    );
    assert!(
        store
            .presence_text("providera", "ab12", "de-de")
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .presence_text("providera", "Ab12", "fr")
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_corrupt_document_reads_as_none() {
    let store = Store::open_in_memory().unwrap();
    store.put_presence_text(&row(text("x", false))).unwrap();
    store
        .lock()
        .execute("UPDATE presence_text_cache SET document = '{nope'", [])
        .unwrap();
    assert_eq!(
        store.presence_text("providera", "Ab12", "de-de").unwrap(),
        None
    );
}

#[test]
fn a_put_adds_no_op_and_nothing_to_an_export() {
    let store = Store::open_in_memory_as(Some("op-device")).unwrap();
    let before = store.ops_since(0, 2000).unwrap().len();
    store.put_presence_text(&row(text("x", true))).unwrap();

    assert_eq!(store.ops_since(0, 2000).unwrap().len(), before);
    let batch = store
        .export_changes(&VersionVector::default(), 1000)
        .unwrap();
    assert!(!serde_json::to_string(&batch).unwrap().contains("Menue"));
    assert!(!serde_json::to_string(&batch).unwrap().contains("Ab12"));
}
