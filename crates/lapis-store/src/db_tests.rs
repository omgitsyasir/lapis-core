use std::sync::Arc;
use std::thread;

use chrono::Duration as TimeDelta;

use super::*;
use crate::StoreError;
use crate::test_support::{at, game};

fn pragma(store: &Store, name: &str) -> String {
    store
        .lock()
        .query_row(&format!("PRAGMA {name}"), [], |row| {
            row.get::<_, rusqlite::types::Value>(0)
        })
        .map(|value| format!("{value:?}"))
        .unwrap()
}

#[test]
fn a_file_database_uses_wal_and_foreign_keys_and_reopens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");

    let store = Store::open(&path).unwrap();
    assert_eq!(pragma(&store, "journal_mode"), "Text(\"wal\")");
    assert_eq!(pragma(&store, "foreign_keys"), "Integer(1)");
    let id = store.upsert_game(&game(70)).unwrap();
    drop(store);

    let reopened = Store::open(&path).unwrap();
    assert!(reopened.game(id).unwrap().is_some());
}

#[test]
fn a_checkpoint_empties_the_write_ahead_log() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    let log = dir.path().join("records.db-wal");

    let store = Store::open(&path).unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    assert!(std::fs::metadata(&log).unwrap().len() > 0);

    store.checkpoint().unwrap();

    assert_eq!(std::fs::metadata(&log).map_or(0, |m| m.len()), 0);
    drop(store);
    assert!(Store::open(&path).unwrap().game(id).unwrap().is_some());
    Store::open_in_memory().unwrap().checkpoint().unwrap();
}

#[test]
fn a_failed_write_rolls_back() {
    let store = Store::open_in_memory().unwrap();

    let result: Result<()> = store.write(|tx| {
        tx.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES ('k', '1', 'now')",
            [],
        )?;
        Err(StoreError::not_found("thing", "x"))
    });

    assert!(result.is_err());
    assert_eq!(store.raw_setting::<i32>("k").unwrap(), None);
}

/// Every thread ends its own sessions on the same game and device; no increment may be lost.
fn play_concurrently(stores: Vec<Arc<Store>>) {
    const SESSIONS: usize = 10;
    let id = stores[0].upsert_game(&game(70)).unwrap();
    let threads: Vec<_> = stores
        .iter()
        .map(|store| {
            let store = Arc::clone(store);
            thread::spawn(move || {
                for _ in 0..SESSIONS {
                    let session = store.start_session(id, "pc", at(0)).unwrap();
                    let ended = at(0) + TimeDelta::seconds(10);
                    assert!(store.end_session(session.id, ended).unwrap().is_some());
                }
            })
        })
        .collect();

    for thread in threads {
        thread.join().unwrap();
    }

    let expected = (stores.len() * SESSIONS) as u64;
    let ledger = stores[0].game(id).unwrap().unwrap().playtime;
    assert_eq!(ledger.session_count(), expected);
    assert_eq!(ledger.total_seconds(), expected * 10);
}

#[test]
fn threads_sharing_an_in_memory_store_lose_nothing() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    play_concurrently(vec![store; 4]);
}

#[test]
fn separate_connections_to_one_file_lose_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    let stores = (0..4)
        .map(|_| Arc::new(Store::open(&path).unwrap()))
        .collect();

    play_concurrently(stores);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn async_callers_share_a_store_through_blocking_tasks() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let tasks: Vec<_> = (1..=8)
        .map(|app_id| {
            let store = Arc::clone(&store);
            tokio::task::spawn_blocking(move || store.upsert_game(&game(app_id)))
        })
        .collect();

    for task in tasks {
        task.await.unwrap().unwrap();
    }
    assert_eq!(store.games().unwrap().len(), 8);
}
