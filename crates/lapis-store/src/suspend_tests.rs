use chrono::Duration;

use super::*;
use crate::test_support::{at, game};

fn running(store: &Store) -> Uuid {
    let id = store.upsert_game(&game(70)).unwrap();
    store
        .set_game_state(id, GameState::Installed, None)
        .unwrap();
    store.claim_running(id).unwrap();
    id
}

fn state(store: &Store, id: Uuid) -> GameState {
    store.game(id).unwrap().unwrap().state
}

#[test]
fn suspended_time_is_not_counted() {
    let store = Store::open_in_memory().unwrap();
    let id = running(&store);
    let session = store.start_session(id, "pc", at(0)).unwrap();
    let half = Duration::milliseconds(600);

    // Three stretches of 10.6 s: cut to seconds once, after adding up.
    for (from, to) in [(10, 20), (30, 40)] {
        assert!(store.suspend_running(id, at(from) + half).unwrap());
        assert_eq!(state(&store, id), GameState::Suspended);
        assert!(!store.suspend_running(id, at(from + 5)).unwrap());
        assert!(store.resume_suspended(id, at(to)).unwrap());
        assert!(!store.resume_suspended(id, at(to + 5)).unwrap());
        assert_eq!(state(&store, id), GameState::Running);
    }
    let end = at(50) + half;

    assert_eq!(store.end_session(session.id, end).unwrap(), Some(31));
    let ledger = store.game(id).unwrap().unwrap().playtime;
    assert_eq!((ledger.total_seconds(), ledger.session_count()), (31, 1));
    assert_eq!(ledger.devices["pc"].first_played, Some(at(0)));
}

#[test]
fn a_session_ended_while_suspended_stops_at_the_suspension() {
    let store = Store::open_in_memory().unwrap();
    let id = running(&store);
    let session = store.start_session(id, "pc", at(0)).unwrap();
    store.suspend_running(id, at(7)).unwrap();

    assert_eq!(store.end_session(session.id, at(50)).unwrap(), Some(7));
    // Nothing is left to count again.
    assert!(store.resume_suspended(id, at(55)).unwrap());
    assert_eq!(store.end_session(session.id, at(58)).unwrap(), None);
    assert!(store.release_running(id).unwrap());
}

#[test]
fn a_clock_that_went_backwards_counts_as_zero() {
    let store = Store::open_in_memory().unwrap();
    let id = running(&store);
    let session = store.start_session(id, "pc", at(20)).unwrap();
    store.suspend_running(id, at(10)).unwrap();
    store.resume_suspended(id, at(30)).unwrap();

    assert_eq!(store.end_session(session.id, at(35)).unwrap(), Some(5));
}

#[test]
fn only_a_running_game_is_suspended_and_releasing_clears_it() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    assert!(!store.suspend_running(id, at(0)).unwrap());
    assert!(!store.resume_suspended(id, at(0)).unwrap());
    assert!(!store.suspend_running(Uuid::new_v4(), at(0)).unwrap());

    let store = Store::open_in_memory().unwrap();
    let id = running(&store);
    store.suspend_running(id, at(0)).unwrap();
    assert!(store.release_running(id).unwrap());
    assert_eq!(state(&store, id), GameState::Installed);
}
