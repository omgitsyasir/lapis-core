use lapis_domain::{GameSource, GameSourceKind, TransferKind};

use super::*;
use crate::test_support::{at, game};

fn job(destination: &str) -> TransferJob {
    let mut job = TransferJob::new(TransferKind::Depot, GameSourceKind::Depot, "Game", at(1));
    job.destination = Some(destination.to_owned());
    job
}

fn created(enqueued: Enqueued) -> TransferJob {
    match enqueued {
        Enqueued::Created(job) => job,
        Enqueued::AlreadyActive(job) => panic!("already active: {}", job.id),
    }
}

#[test]
fn enqueue_is_atomic_and_one_active_job_per_game() {
    let store = Store::open_in_memory().unwrap();
    let mut new = game(70);
    new.sources = vec![GameSource::new(GameSourceKind::Depot, "depot", "70")];
    let first = created(store.enqueue_transfer(&new, job("/games/a")).unwrap());

    assert!(first.record_created);
    assert_eq!(first.previous_game_state, Some(GameState::Catalog));
    let record = store.game(first.game_id.unwrap()).unwrap().unwrap();
    assert_eq!(record.state, GameState::Queued);
    assert_eq!(record.sources, new.sources);

    let second = store.enqueue_transfer(&game(70), job("/games/b")).unwrap();
    assert_eq!(second, Enqueued::AlreadyActive(first.clone()));
    assert_eq!(store.transfers(None, 10).unwrap(), [first]);

    // The new record is inserted before the transition is refused.
    let mut running = game(71);
    running.state = GameState::Running;
    assert!(store.enqueue_transfer(&running, job("/games/c")).is_err());
    assert_eq!(store.games().unwrap().len(), 1);
    assert_eq!(store.transfers(None, 10).unwrap().len(), 1);
}

#[test]
fn enqueue_refuses_a_running_game_and_a_taken_destination() {
    let store = Store::open_in_memory().unwrap();
    let mut running = game(70);
    running.state = GameState::Running;
    running.install_dir = Some("/games/Running".into());
    let id = store.upsert_game(&running).unwrap();

    assert!(matches!(
        store.enqueue_transfer(&running, job("/games/Running")),
        Err(StoreError::Domain(_))
    ));
    for destination in ["/games/running", "/games/Running/inside", "\\games"] {
        assert!(matches!(
            store.enqueue_transfer(&game(71), job(destination)),
            Err(StoreError::DestinationTaken(_))
        ));
    }
    assert_eq!(store.games().unwrap().len(), 1);
    assert!(store.transfers(None, 10).unwrap().is_empty());
    assert_eq!(store.game(id).unwrap().unwrap().state, GameState::Running);

    created(
        store
            .enqueue_transfer(&game(71), job("/games/new"))
            .unwrap(),
    );
    assert!(matches!(
        store.enqueue_transfer(&game(72), job("/games/NEW/")),
        Err(StoreError::DestinationTaken(_))
    ));

    store
        .set_game_state(id, GameState::Installed, None)
        .unwrap();
    assert!(matches!(
        store.enqueue_transfer(&running, job("/games/elsewhere")),
        Err(StoreError::InstallElsewhere(_))
    ));
}

#[test]
fn resume_requeues_the_job_and_its_game() {
    let store = Store::open_in_memory().unwrap();
    let mut job = created(store.enqueue_transfer(&game(70), job("/games/a")).unwrap());
    assert!(matches!(
        store.resume_transfer(job.id, at(2)),
        Err(StoreError::NotResumable(_))
    ));

    job.transition_to(TransferState::Cancelled, at(3)).unwrap();
    store.save_transfer(&job).unwrap();
    let game_id = job.game_id.unwrap();
    store
        .set_game_state(game_id, GameState::Catalog, None)
        .unwrap();

    let resumed = store.resume_transfer(job.id, at(4)).unwrap();
    assert_eq!(resumed.state, TransferState::Queued);
    assert_eq!(resumed.previous_game_state, Some(GameState::Catalog));
    let record = store.game(game_id).unwrap().unwrap();
    assert_eq!(record.state, GameState::Queued);
}

#[test]
fn resume_clears_the_paused_detail() {
    let store = Store::open_in_memory().unwrap();
    let mut job = created(store.enqueue_transfer(&game(70), job("/games/a")).unwrap());
    job.transition_to(TransferState::Paused, at(2)).unwrap();
    store.save_transfer(&job).unwrap();
    let game_id = job.game_id.unwrap();
    store
        .set_game_state(game_id, GameState::Queued, Some("Paused"))
        .unwrap();

    store.resume_transfer(job.id, at(3)).unwrap();

    let record = store.game(game_id).unwrap().unwrap();
    assert_eq!(record.state_detail, None);
}
