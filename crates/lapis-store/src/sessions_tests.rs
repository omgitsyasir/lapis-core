use chrono::Duration;

use super::*;
use crate::test_support::{at, game};

#[test]
fn ending_a_session_counts_it_once() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let session = store.start_session(id, "pc", at(0)).unwrap();
    let end = at(0) + Duration::seconds(90);

    assert_eq!(store.end_session(session.id, end).unwrap(), Some(90));
    assert_eq!(store.end_session(session.id, end).unwrap(), None);

    let ledger = store.game(id).unwrap().unwrap().playtime;
    assert_eq!((ledger.total_seconds(), ledger.session_count()), (90, 1));
    assert_eq!(store.sessions(id).unwrap()[0].ended_at, Some(end));
}

#[test]
fn sessions_need_a_game_and_go_with_it() {
    let store = Store::open_in_memory().unwrap();
    assert!(store.start_session(Uuid::new_v4(), "pc", at(0)).is_err());
    assert!(store.end_session(Uuid::new_v4(), at(0)).is_err());

    let id = store.upsert_game(&game(70)).unwrap();
    store.start_session(id, "pc", at(0)).unwrap();
    store.delete_game(id).unwrap();
    assert!(store.sessions(id).unwrap().is_empty());
}

#[test]
fn open_sessions_carry_their_process() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let later = store.start_session(id, "pc", at(5)).unwrap();
    let earlier = store.start_session(id, "pc", at(1)).unwrap();
    assert_eq!((earlier.pid, earlier.process_started), (None, None));

    store.set_session_process(later.id, 42, Some(7)).unwrap();
    assert!(store.set_session_process(Uuid::new_v4(), 1, None).is_err());

    let open = store.list_open_sessions().unwrap();
    assert_eq!(open[0].id, earlier.id);
    assert_eq!((open[1].pid, open[1].process_started), (Some(42), Some(7)));

    store.end_session(earlier.id, at(2)).unwrap();
    assert_eq!(store.list_open_sessions().unwrap().len(), 1);
}

#[test]
fn abandoned_sessions_are_never_counted() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let session = store.start_session(id, "pc", at(1)).unwrap();

    assert!(store.abandon_session(session.id).unwrap());
    assert!(!store.abandon_session(session.id).unwrap());
    assert_eq!(store.end_session(session.id, at(30)).unwrap(), None);

    assert!(store.list_open_sessions().unwrap().is_empty());
    assert_eq!(store.sessions(id).unwrap()[0].ended_at, Some(at(1)));
    let ledger = store.game(id).unwrap().unwrap().playtime;
    assert_eq!((ledger.total_seconds(), ledger.session_count()), (0, 0));
}
