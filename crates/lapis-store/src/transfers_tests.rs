use lapis_domain::GameSourceKind;

use super::*;
use crate::test_support::{at, game};

fn job(kind: TransferKind, second: u32) -> TransferJob {
    TransferJob::new(kind, GameSourceKind::Depot, "Game", at(second))
}

fn advance(store: &Store, job: &mut TransferJob, to: TransferState) {
    job.transition_to(to, at(30)).unwrap();
    store.save_transfer(job).unwrap();
}

#[test]
fn saves_reads_updates_and_deletes() {
    let store = Store::open_in_memory().unwrap();
    let mut depot = job(TransferKind::Depot, 1);
    let swarm = job(TransferKind::Swarm, 2);
    store.save_transfer(&depot).unwrap();
    store.save_transfer(&swarm).unwrap();

    depot.bytes_done = 10;
    store.save_transfer(&depot).unwrap();

    assert_eq!(store.transfer(depot.id).unwrap(), Some(depot.clone()));
    assert_eq!(
        store.transfers(None, 10).unwrap(),
        [swarm.clone(), depot.clone()]
    );
    assert_eq!(
        store.transfers(Some(TransferKind::Depot), 10).unwrap(),
        std::slice::from_ref(&depot)
    );
    assert!(store.delete_transfer(depot.id).unwrap());
    assert_eq!(store.transfer(depot.id).unwrap(), None);
}

#[test]
fn an_illegal_state_change_is_refused() {
    let store = Store::open_in_memory().unwrap();
    let mut finished = job(TransferKind::Depot, 1);
    store.save_transfer(&finished).unwrap();
    advance(&store, &mut finished, TransferState::Running);
    advance(&store, &mut finished, TransferState::Completed);

    let mut reopened = finished.clone();
    reopened.state = TransferState::Running;
    assert!(store.save_transfer(&reopened).is_err());
    assert_eq!(store.transfer(finished.id).unwrap(), Some(finished));
}

#[test]
fn startup_interrupts_active_jobs_and_pruning_keeps_them() {
    let store = Store::open_in_memory().unwrap();
    let mut jobs: Vec<_> = (1..=4).map(|i| job(TransferKind::Depot, i)).collect();
    for job in &jobs {
        store.save_transfer(job).unwrap();
    }
    advance(&store, &mut jobs[0], TransferState::Failed);
    advance(&store, &mut jobs[1], TransferState::Cancelled);
    advance(&store, &mut jobs[2], TransferState::Running);

    assert_eq!(store.prune_transfers(1).unwrap(), 1);
    assert_eq!(store.transfer(jobs[0].id).unwrap(), None);

    assert_eq!(store.mark_transfers_interrupted(at(40)).unwrap(), 2);
    let interrupted = store.transfer(jobs[2].id).unwrap().unwrap();
    assert_eq!(interrupted.state, TransferState::Interrupted);
    assert_eq!(interrupted.ended_at, Some(at(40)));
    assert!(interrupted.can_resume());
}

#[test]
fn a_job_outlives_its_game_and_needs_it_to_exist() {
    let store = Store::open_in_memory().unwrap();
    let mut orphan = job(TransferKind::Depot, 1);
    orphan.game_id = Some(Uuid::new_v4());
    assert!(store.save_transfer(&orphan).is_err());

    orphan.game_id = Some(store.upsert_game(&game(70)).unwrap());
    store.save_transfer(&orphan).unwrap();
    store.delete_game(orphan.game_id.unwrap()).unwrap();

    assert_eq!(store.transfer(orphan.id).unwrap().unwrap().game_id, None);
}
