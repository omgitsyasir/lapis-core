//! Jobs whose commit stopped part way.

use std::fs;
use std::path::Path;
use std::time::Duration;

use chrono::Utc;
use lapis_domain::{GameState, TransferJob, TransferState};
use lapis_store::{Enqueued, GameSettle};

use crate::ManagerError;
use crate::paths;
use crate::recovery::tests::{assert_updated, committing_update, retire};
use crate::request::new_records;
use crate::test_support::{Harness, Plan, V1, read};

/// Records the job as a failed commit: `Failed`, its game `Broken`, `pending_commit` kept.
fn mark_half_applied(h: &Harness, job: &mut TransferJob) {
    job.transition_to(TransferState::Failed, Utc::now())
        .unwrap();
    let broken = GameSettle {
        state: GameState::Broken,
        detail: None,
        clear_overlay: false,
    };
    h.store.settle_transfer(job, Some(&broken)).unwrap();
}

async fn soon<T>(work: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(5), work)
        .await
        .expect("still waiting")
}

#[tokio::test]
async fn resuming_a_half_applied_job_finishes_the_swap() {
    let h = Harness::new(vec![Plan::deliver(V1)]).await;
    let mut job = committing_update(&h).await;
    retire(&h, &job);
    mark_half_applied(&h, &mut job);

    h.manager.resume(job.id).await.unwrap();
    h.manager.wait(job.id).await.unwrap();

    assert_updated(&h, &job).await;
    assert_eq!(h.fake.calls(), 1);
}

/// A failed commit that swapped nothing, just resumed; its provider would not return.
async fn resumed_without_a_swap() -> (Harness, TransferJob, tokio::sync::watch::Sender<bool>) {
    let (again, open) = Plan::deliver(&[("game.exe", "v2")]).gated();
    let h = Harness::new(vec![Plan::deliver(V1), again]).await;
    let mut job = committing_update(&h).await;
    job.steps[0].state = TransferState::Queued;
    mark_half_applied(&h, &mut job);
    // The test runtime is single-threaded, so the task has not run when this returns.
    h.manager.resume(job.id).await.unwrap();
    (h, job, open)
}

#[tokio::test]
async fn discard_stops_a_resumed_job_that_had_swapped_nothing() {
    let (h, job, _open) = resumed_without_a_swap().await;

    soon(h.manager.discard(job.id)).await.unwrap();

    assert_eq!(read(h.destination(70).join("game.exe")), "v1");
    assert_eq!(h.state(70), GameState::Installed);
    assert!(!h.staging(70, &job).exists());
    assert_eq!(h.manager.job(job.id).await.unwrap(), None);
}

#[tokio::test]
async fn shutdown_interrupts_a_resumed_job_that_had_swapped_nothing() {
    let (h, job, _open) = resumed_without_a_swap().await;

    soon(h.manager.shutdown()).await;

    let job = h.manager.job(job.id).await.unwrap().unwrap();
    assert_eq!(job.state, TransferState::Interrupted);
    assert_eq!(h.state(70), GameState::Installed);
}

#[tokio::test]
async fn a_half_applied_fresh_install_blocks_another_transfer_of_the_game() {
    let h = Harness::new(Vec::new()).await;
    let (game, job) = new_records(h.request(70));
    let Enqueued::Created(mut job) = h.store.enqueue_transfer(&game, job).unwrap() else {
        panic!("not created");
    };
    job.transition_to(TransferState::Running, Utc::now())
        .unwrap();
    job.pending_commit = Some(lapis_domain::PendingCommit {
        tree_hash: crate::test_support::hash_of(V1),
        install_size_bytes: 2,
        protection: Default::default(),
        replaces_existing: false,
    });
    h.store.save_transfer(&job).unwrap();
    crate::test_support::write_files(&h.destination(70), V1);
    mark_half_applied(&h, &mut job);

    let mut elsewhere = h.request(70);
    elsewhere.destination = h.destination(71);
    assert!(matches!(
        h.manager.enqueue(elsewhere).await,
        Err(ManagerError::HalfApplied(id)) if id == job.id
    ));
    assert_eq!(h.state(70), GameState::Broken);
    assert_eq!(h.manager.jobs(10).await.unwrap().len(), 1);
}

/// Stops the folder being listed, so that a commit can't be inspected.
#[cfg(windows)]
fn unlistable(path: &Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;

    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    fs::File::options()
        .read(true)
        .share_mode(0)
        .custom_flags(BACKUP_SEMANTICS)
        .open(path)
        .unwrap()
}

#[cfg(unix)]
struct Unlistable(std::path::PathBuf);

#[cfg(unix)]
impl Drop for Unlistable {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
    }
}

#[cfg(unix)]
fn unlistable(path: &Path) -> Unlistable {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
    Unlistable(path.to_path_buf())
}

#[tokio::test]
async fn recovery_fails_a_commit_it_cannot_inspect() {
    let mut h = Harness::new(vec![Plan::deliver(V1)]).await;
    let job = committing_update(&h).await;
    // Staging, retired and a destination: only listing the last tells what happened.
    retire(&h, &job);
    fs::create_dir(h.destination(70)).unwrap();
    let held = unlistable(&h.destination(70));
    assert!(fs::read_dir(h.destination(70)).is_err());

    let report = h.restart().await;
    drop(held);

    assert_eq!(report.failed.len(), 1);
    assert!(report.interrupted.is_empty());
    let stored = h.manager.job(job.id).await.unwrap().unwrap();
    assert_eq!(stored.state, TransferState::Failed);
    assert!(stored.pending_commit.is_some());
    assert_eq!(h.state(70), GameState::Broken);
    assert!(paths::retired_dir(&h.destination(70), job.id).is_dir());
}
