use chrono::Duration;

use super::*;
use crate::Closed;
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

/// A session started at second 0 and last seen at `seen`.
fn seen(seen: u32) -> (Store, Uuid, Uuid) {
    let store = Store::open_in_memory().unwrap();
    let mut installed = game(70);
    installed.state = lapis_domain::GameState::Installed;
    let game = store.upsert_game(&installed).unwrap();
    let session = store.start_session(game, "pc", at(0)).unwrap();
    assert_eq!(session.last_seen, Some(at(0)));
    assert!(store.touch_session(session.id, at(seen)).unwrap());
    (store, game, session.id)
}

#[test]
fn an_estimated_end_is_the_evidence_up_to_the_cap() {
    for (evidence, cap, counted) in [(20, 30, 20), (40, 30, 30)] {
        let (store, game, id) = seen(10);
        let closed = store.close_session_estimated(id, at(evidence), at(cap));
        assert_eq!(closed.unwrap(), Closed::Counted(counted));
        let session = &store.sessions(game).unwrap()[0];
        assert_eq!(
            session.ended_at,
            Some(at(0) + Duration::seconds(counted as i64))
        );
        assert!(session.estimated);
        let ledger = store.game(game).unwrap().unwrap().playtime;
        assert_eq!(ledger.total_seconds(), counted);

        let again = store.close_session_estimated(id, at(50), at(50));
        assert_eq!(again.unwrap(), Closed::AlreadyEnded);
        assert!(!store.touch_session(id, at(50)).unwrap());
    }
}

#[test]
fn an_estimate_keeps_suspended_time_out() {
    let (store, game, id) = seen(5);
    store.claim_running(game).unwrap();
    store.suspend_running(game, at(10)).unwrap();
    // Evidence older than the closed stretch doesn't shorten it, and the gap stays out.
    let closed = store.close_session_estimated(id, at(5), at(30));
    assert_eq!(closed.unwrap(), Closed::Counted(10));

    let (store, game, id) = seen(5);
    store.claim_running(game).unwrap();
    store.suspend_running(game, at(10)).unwrap();
    store.resume_suspended(game, at(20)).unwrap();
    assert_eq!(store.sessions(game).unwrap()[0].last_seen, Some(at(5)));
    let closed = store.close_session_estimated(id, at(25), at(30));
    assert_eq!(closed.unwrap(), Closed::Counted(15));
    let all = store.play_intervals(at(0), at(59), None).unwrap();
    let spans: Vec<_> = all.iter().map(|i| (i.started_at, i.ended_at)).collect();
    assert_eq!(spans, [(at(0), Some(at(10))), (at(20), Some(at(25)))]);
    assert!(all.iter().all(|i| i.estimated && i.game_id == game));
    let none = store.play_intervals(at(10), at(20), Some(game)).unwrap();
    assert!(none.is_empty());
}

#[test]
fn an_estimate_that_ends_at_the_start_abandons() {
    let (store, game, id) = seen(0);
    let closed = store.close_session_estimated(id, at(0), at(30));
    assert_eq!(closed.unwrap(), Closed::Abandoned);
    let session = &store.sessions(game).unwrap()[0];
    assert_eq!((session.ended_at, session.estimated), (Some(at(0)), false));
    let ledger = store.game(game).unwrap().unwrap().playtime;
    assert_eq!(ledger.session_count(), 0);
    assert!(
        store
            .play_intervals(at(0), at(59), None)
            .unwrap()
            .is_empty()
    );
}
