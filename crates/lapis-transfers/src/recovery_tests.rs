use std::fs;

use chrono::Utc;
use lapis_domain::{
    GameState, PendingCommit, ProtectionInfo, TransferJob, TransferState, TransferStep,
};
use lapis_store::{Enqueued, GameSettle};

use crate::ManagerError;
use crate::paths;
use crate::request::new_records;
use crate::test_support::{Harness, Plan, V1, read, write_files};

const V2: crate::test_support::Files = &[("game.exe", "v2")];

/// An update of an installed game, persisted as a crash during its commit would leave it,
/// with the new files staged and not yet swapped.
pub(crate) async fn committing_update(h: &Harness) -> TransferJob {
    h.install(70).await;
    let (game, job) = new_records(h.request(70));
    let Enqueued::Created(mut job) = h.store.enqueue_transfer(&game, job).unwrap() else {
        panic!("not created");
    };
    let staging = h.staging(70, &job);
    write_files(&staging, V2);
    let manifest = lapis_fs::hash_tree(&staging).unwrap();
    lapis_fs::save_tree_manifest(&staging, &manifest).unwrap();

    job.transition_to(TransferState::Running, Utc::now())
        .unwrap();
    let done = |name: &str, state, progress| TransferStep {
        name: name.to_owned(),
        state,
        progress,
    };
    job.steps = vec![
        done("Downloading", TransferState::Completed, Some(1.0)),
        done("Finalizing", TransferState::Running, Some(0.0)),
    ];
    job.pending_commit = Some(PendingCommit {
        tree_hash: manifest.root,
        install_size_bytes: 2,
        protection: ProtectionInfo::default(),
        replaces_existing: true,
    });
    h.store.save_transfer(&job).unwrap();
    job
}

pub(crate) fn retire(h: &Harness, job: &TransferJob) {
    let retired = paths::retired_dir(&h.destination(70), job.id);
    fs::rename(h.destination(70), retired).unwrap();
}

fn swap(h: &Harness, job: &TransferJob) {
    retire(h, job);
    fs::rename(h.staging(70, job), h.destination(70)).unwrap();
}

/// Recovery finished the update: the new files are in, recorded, and nothing is left over.
pub(crate) async fn assert_updated(h: &Harness, job: &TransferJob) {
    let job = h.manager.job(job.id).await.unwrap().unwrap();
    assert_eq!(job.state, TransferState::Completed);
    assert_eq!(job.pending_commit, None);
    assert_eq!(read(h.destination(70).join("game.exe")), "v2");
    assert_eq!(h.state(70), GameState::Installed);
    let hash = crate::test_support::hash_of(V2).to_string();
    assert_eq!(h.game(70).unwrap().tree_hash, Some(hash));
    assert!(!h.staging(70, &job).exists());
    assert!(!paths::retired_dir(&h.destination(70), job.id).exists());
}

#[tokio::test]
async fn recovery_finishes_a_half_done_swap() {
    let mut h = Harness::new(vec![Plan::deliver(V1)]).await;
    let job = committing_update(&h).await;
    retire(&h, &job);

    let report = h.restart().await;

    assert_eq!(report.committed, [job.id]);
    assert!(report.failed.is_empty() && report.interrupted.is_empty());
    assert_updated(&h, &job).await;
}

#[tokio::test]
async fn recovery_commits_a_swapped_install() {
    let mut h = Harness::new(vec![Plan::deliver(V1)]).await;
    let job = committing_update(&h).await;
    swap(&h, &job);

    let report = h.restart().await;

    assert_eq!(report.committed, [job.id]);
    assert_updated(&h, &job).await;
}

#[tokio::test]
async fn recovery_reruns_an_unswapped_commit() {
    let mut h = Harness::new(vec![Plan::deliver(V1)]).await;
    let job = committing_update(&h).await;

    let report = h.restart().await;

    assert_eq!(report.interrupted, [job.id]);
    assert!(report.committed.is_empty());
    let stored = h.manager.job(job.id).await.unwrap().unwrap();
    assert_eq!(stored.state, TransferState::Interrupted);
    assert_eq!(stored.pending_commit, None);
    assert_eq!(read(h.destination(70).join("game.exe")), "v1");
    assert_eq!(h.state(70), GameState::Installed);

    h.manager.resume(job.id).await.unwrap();
    h.manager.wait(job.id).await.unwrap();
    assert_updated(&h, &job).await;
    assert_eq!(h.fake.calls(), 1);
}

#[tokio::test]
async fn discard_rolls_back_a_half_applied_update() {
    let h = Harness::new(vec![Plan::deliver(V1)]).await;
    let mut job = committing_update(&h).await;
    swap(&h, &job);
    job.transition_to(TransferState::Failed, Utc::now())
        .unwrap();
    let broken = GameSettle {
        state: GameState::Broken,
        detail: None,
        clear_overlay: true,
    };
    h.store.settle_transfer(&job, Some(&broken)).unwrap();
    assert!(matches!(
        h.manager.enqueue(h.request(70)).await,
        Err(ManagerError::HalfApplied(id)) if id == job.id
    ));

    h.manager.discard(job.id).await.unwrap();

    assert_eq!(read(h.destination(70).join("game.exe")), "v1");
    assert_eq!(h.state(70), GameState::Installed);
    assert!(!h.staging(70, &job).exists());
    assert!(!paths::retired_dir(&h.destination(70), job.id).exists());
    assert_eq!(h.manager.job(job.id).await.unwrap(), None);
}

#[tokio::test]
async fn recovery_interrupts_active_jobs_without_starting_them() {
    let mut h = Harness::new(Vec::new()).await;
    let mut ids = Vec::new();
    for (app_id, state) in [(71, TransferState::Queued), (72, TransferState::Paused)] {
        let (game, job) = new_records(h.request(app_id));
        let Enqueued::Created(mut job) = h.store.enqueue_transfer(&game, job).unwrap() else {
            panic!("not created");
        };
        job.transition_to(state, Utc::now()).unwrap();
        h.store.save_transfer(&job).unwrap();
        ids.push(job.id);
    }

    let mut report = h.restart().await;

    report.interrupted.sort();
    ids.sort();
    assert_eq!(report.interrupted, ids);
    for id in ids {
        let job = h.manager.job(id).await.unwrap().unwrap();
        assert_eq!(job.state, TransferState::Interrupted);
    }
    assert_eq!(h.state(71), GameState::Catalog);
    assert_eq!(h.fake.calls(), 0);
}
