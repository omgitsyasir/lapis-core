use std::sync::atomic::Ordering;

use lapis_domain::{GameState, TransferState};
use uuid::Uuid;

use crate::registry::{Phase, Registry, Signal};
use crate::test_support::{Harness, Plan, V1, until};

#[tokio::test]
async fn pause_frees_the_slot_and_resume_keeps_the_attempt() {
    let (first, _never) = Plan::deliver(V1).gated();
    let (second, open) = Plan::deliver(V1).gated();
    let h = Harness::with_slots(1, vec![first, second, Plan::deliver(V1)]).await;
    let first = h.enqueue(70).await;
    h.called(1).await;
    let second = h.enqueue(71).await;

    let paused = h.manager.pause(first.id).await.unwrap();
    assert_eq!(paused.state, TransferState::Paused);
    let game = h.game(70).unwrap();
    assert_eq!(game.state, GameState::Queued);
    assert_eq!(game.state_detail.as_deref(), Some("Paused"));
    h.called(2).await;
    assert!(h.staging(70, &first).join("game.exe").is_file());

    h.manager.resume(first.id).await.unwrap();
    open.send_replace(true);
    h.manager.wait(second.id).await.unwrap();
    let done = h.manager.wait(first.id).await.unwrap();
    assert_eq!((done.state, done.attempt), (TransferState::Completed, 1));
    assert_eq!(h.state(70), GameState::Installed);
}

#[tokio::test]
async fn cancel_reverts_the_game_and_keeps_staging() {
    let (busy, _never) = Plan::deliver(V1).gated();
    let h = Harness::with_slots(1, vec![Plan::deliver(V1), busy]).await;
    h.install(70).await;

    let other = h.enqueue(71).await;
    h.called(2).await;
    let update = h.enqueue(70).await;
    assert_eq!(h.state(70), GameState::Queued);
    let cancelled = h.manager.cancel(update.id).await.unwrap();
    assert_eq!(cancelled.state, TransferState::Cancelled);
    assert_eq!(h.state(70), GameState::Installed);

    let cancelled = h.manager.cancel(other.id).await.unwrap();
    assert_eq!(cancelled.state, TransferState::Cancelled);
    assert_eq!(h.state(71), GameState::Catalog);
    assert!(h.staging(71, &other).join("game.exe").is_file());
}

#[tokio::test]
async fn discard_removes_staging_and_the_record_it_created() {
    let (plan, _never) = Plan::deliver(V1).gated();
    let h = Harness::new(vec![plan]).await;
    let job = h.enqueue(70).await;
    h.called(1).await;
    let staging = h.staging(70, &job);
    until(|| staging.join("game.exe").is_file()).await;

    h.manager.discard(job.id).await.unwrap();

    assert!(!staging.exists());
    assert!(h.game(70).is_none());
    assert_eq!(h.manager.job(job.id).await.unwrap(), None);
}

#[tokio::test]
async fn a_provider_that_ignores_cancel_is_aborted() {
    let (plan, _never) = Plan::deliver(V1).gated();
    let h = Harness::new(vec![plan.ignoring_cancel()]).await;
    let job = h.enqueue(70).await;
    h.called(1).await;

    let cancelled = h.manager.cancel(job.id).await.unwrap();
    assert_eq!(cancelled.state, TransferState::Cancelled);
    let settled = h.manager.wait(job.id).await.unwrap();

    assert_eq!(settled.state, TransferState::Cancelled);
    assert_eq!(h.fake.dropped.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn shutdown_interrupts_tasks_and_refuses_new_ones() {
    let (plan, _never) = Plan::deliver(V1).gated();
    let h = Harness::new(vec![plan]).await;
    let job = h.enqueue(70).await;
    h.called(1).await;

    h.manager.shutdown().await;

    let job = h.manager.job(job.id).await.unwrap().unwrap();
    assert_eq!(job.state, TransferState::Interrupted);
    assert_eq!(h.state(70), GameState::Catalog);
    assert!(h.manager.enqueue(h.request(71)).await.is_err());
    assert!(h.manager.resume(job.id).await.is_err());
}

#[test]
fn a_closed_registry_stops_a_task_from_advancing() {
    let registry = Registry::default();
    let ticket = registry
        .register(Uuid::new_v4(), Phase::Committing)
        .unwrap();
    let (handle, _done) = registry.attach(ticket);

    registry.close();

    assert_eq!(handle.advance(Phase::Downloading), Err(Signal::Shutdown));
}
