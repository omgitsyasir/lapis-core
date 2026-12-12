use lapis_domain::{GameSourceKind, TransferKind, TransferStep};

use super::*;
use crate::Enqueued;
use crate::test_support::{at, game};

fn queued(store: &Store, app_id: u64, state: GameState) -> TransferJob {
    let mut job = TransferJob::new(TransferKind::Depot, GameSourceKind::Depot, "Game", at(1));
    job.destination = Some(format!("/games/{app_id}"));
    job.steps = vec![TransferStep {
        name: "Downloading".into(),
        state: TransferState::Queued,
        progress: None,
    }];
    let mut new = game(app_id);
    new.state = state;
    match store.enqueue_transfer(&new, job).unwrap() {
        Enqueued::Created(job) | Enqueued::AlreadyActive(job) => job,
    }
}

fn advance(store: &Store, job: &mut TransferJob, to: TransferState) {
    job.transition_to(to, at(2)).unwrap();
    store.settle_transfer(job, None).unwrap();
}

fn state_of(store: &Store, job: &TransferJob) -> GameState {
    store.game(job.game_id.unwrap()).unwrap().unwrap().state
}

#[test]
fn progress_only_lands_on_a_running_job() {
    let store = Store::open_in_memory().unwrap();
    let mut job = queued(&store, 70, GameState::Catalog);
    let tick = TransferProgressUpdate {
        bytes_done: 5,
        bytes_total: Some(10),
        step_progress: Some(0.5),
        ..Default::default()
    };
    advance(&store, &mut job, TransferState::Running);
    assert!(store.update_transfer_progress(job.id, &tick).unwrap());
    let stored = store.transfer(job.id).unwrap().unwrap();
    assert_eq!(
        (stored.bytes_done, stored.steps[0].progress),
        (5, Some(0.5))
    );

    let late = TransferProgressUpdate {
        bytes_done: 9,
        ..tick
    };
    for stopped in [TransferState::Paused, TransferState::Cancelled] {
        job = store.transfer(job.id).unwrap().unwrap();
        advance(&store, &mut job, stopped);
        assert!(!store.update_transfer_progress(job.id, &late).unwrap());
        assert_eq!(store.transfer(job.id).unwrap(), Some(job.clone()));
    }
}

#[test]
fn interrupting_reverts_games_and_orphans() {
    let store = Store::open_in_memory().unwrap();
    let mut update = queued(&store, 70, GameState::Installed);
    advance(&store, &mut update, TransferState::Running);
    store
        .set_game_state(update.game_id.unwrap(), GameState::Transferring, None)
        .unwrap();
    let fresh = queued(&store, 71, GameState::Available);
    let mut orphan = game(72);
    orphan.state = GameState::Queued;
    let orphan = store.upsert_game(&orphan).unwrap();

    assert_eq!(store.mark_transfers_interrupted(at(3)).unwrap(), 2);

    assert_eq!(state_of(&store, &update), GameState::Installed);
    assert_eq!(state_of(&store, &fresh), GameState::Available);
    let orphan = store.game(orphan).unwrap().unwrap();
    assert_eq!(orphan.state, GameState::Catalog);
}

#[test]
fn prune_completed_keeps_resumable_jobs() {
    let store = Store::open_in_memory().unwrap();
    let mut failed = queued(&store, 70, GameState::Catalog);
    advance(&store, &mut failed, TransferState::Failed);
    for app_id in 71..74 {
        let mut job = queued(&store, app_id, GameState::Catalog);
        advance(&store, &mut job, TransferState::Running);
        advance(&store, &mut job, TransferState::Completed);
    }

    assert_eq!(store.prune_completed_transfers(1).unwrap(), 2);
    assert_eq!(store.transfers(None, 10).unwrap().len(), 2);
    assert!(store.transfer(failed.id).unwrap().is_some());
}

#[test]
fn discarding_removes_a_record_the_job_made_and_never_an_active_job() {
    let store = Store::open_in_memory().unwrap();
    let mut job = queued(&store, 70, GameState::Catalog);
    assert!(matches!(
        store.discard_transfer(job.id),
        Err(StoreError::TransferActive(_))
    ));

    advance(&store, &mut job, TransferState::Cancelled);
    assert!(store.discard_transfer(job.id).unwrap());
    assert!(!store.discard_transfer(job.id).unwrap());
    assert!(store.games().unwrap().is_empty());
}

#[test]
fn a_game_that_needs_an_action_keeps_saying_so() {
    let needs_action = |store: &Store, job: &TransferJob| {
        let game = store.game(job.game_id.unwrap()).unwrap().unwrap();
        assert_eq!(game.state, GameState::Staged);
        assert_eq!(game.state_detail.as_deref(), Some(crate::NEEDS_ACTION));
    };
    for stopped in [TransferState::Cancelled, TransferState::Failed] {
        let store = Store::open_in_memory().unwrap();
        let mut job = queued(&store, 70, GameState::Staged);
        advance(&store, &mut job, TransferState::Running);
        job.transition_to(stopped, at(3)).unwrap();
        let back = GameSettle {
            state: GameState::Staged,
            detail: None,
            clear_overlay: false,
        };
        store.settle_transfer(&job, Some(&back)).unwrap();
        needs_action(&store, &job);
    }

    let store = Store::open_in_memory().unwrap();
    let job = queued(&store, 70, GameState::Staged);
    store.mark_transfers_interrupted(at(3)).unwrap();
    needs_action(&store, &job);
}
