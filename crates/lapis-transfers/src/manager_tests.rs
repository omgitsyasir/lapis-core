use std::fs;

use lapis_domain::{GameState, TransferState};
use lapis_store::Enqueued;

use crate::test_support::{Harness, Plan, V1, read, write_files};
use crate::{ManagerError, TransferEvent};

#[tokio::test]
async fn installs_a_delivery_and_marks_the_game_installed() {
    let h = Harness::new(vec![Plan::deliver(V1)]).await;
    let mut events = h.manager.subscribe();
    let job = h.install(70).await;

    assert_eq!(job.state, TransferState::Completed);
    let at_call = h.fake.seen.lock().unwrap()[0].clone().unwrap();
    assert_eq!(at_call.state, TransferState::Running);
    assert_eq!(job.log_tail, ["fetching"]);

    let game = h.game(70).unwrap();
    assert_eq!(game.state, GameState::Installed);
    assert_eq!(game.install_dir, Some(h.destination(70)));
    assert_eq!(game.install_size_bytes, Some(2));
    let hash = crate::test_support::hash_of(V1).to_string();
    assert_eq!(game.tree_hash, Some(hash));
    assert!(h.destination(70).join(".lapis-vanilla/tree.json").is_file());
    assert_eq!(read(h.destination(70).join("game.exe")), "v1");
    assert!(!h.staging(70, &job).exists());
    assert!(matches!(events.try_recv(), Ok(TransferEvent::Changed(_))));
}

#[tokio::test]
async fn a_delivery_without_a_launch_action_is_staged() {
    let h = Harness::new(vec![Plan::deliver(V1).without_actions()]).await;
    h.install(70).await;

    let game = h.game(70).unwrap();
    assert_eq!(game.state, GameState::Staged);
    assert_eq!(game.state_detail.as_deref(), Some("needs a launch action"));
}

#[tokio::test]
async fn a_second_enqueue_returns_the_active_job() {
    let (plan, open) = Plan::deliver(V1).gated();
    let h = Harness::new(vec![plan]).await;
    let first = h.enqueue(70).await;
    h.called(1).await;

    let second = h.manager.enqueue(h.request(70)).await.unwrap();
    assert!(matches!(second, Enqueued::AlreadyActive(job) if job.id == first.id));
    assert_eq!(h.manager.jobs(10).await.unwrap().len(), 1);

    open.send_replace(true);
    h.manager.wait(first.id).await.unwrap();
    assert_eq!(h.fake.calls(), 1);
}

#[tokio::test]
async fn concurrency_is_limited() {
    let (first, open) = Plan::deliver(V1).gated();
    let h = Harness::with_slots(1, vec![first, Plan::deliver(V1)]).await;
    let first = h.enqueue(70).await;
    h.called(1).await;
    let second = h.enqueue(71).await;

    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    assert_eq!(h.fake.calls(), 1);
    assert_eq!(h.state(71), GameState::Queued);

    open.send_replace(true);
    for job in [first, second] {
        let job = h.manager.wait(job.id).await.unwrap();
        assert_eq!(job.state, TransferState::Completed);
    }
}

#[tokio::test]
async fn a_panicking_provider_fails_only_its_job() {
    let (other, open) = Plan::deliver(V1).gated();
    let h = Harness::new(vec![other, Plan::panicking()]).await;
    let other = h.enqueue(70).await;
    h.called(1).await;
    let job = h.install(71).await;

    assert_eq!(job.state, TransferState::Failed);
    assert_eq!(job.error.unwrap().code, "provider.panic");
    assert_eq!(h.state(71), GameState::Catalog);
    open.send_replace(true);
    let other = h.manager.wait(other.id).await.unwrap();
    assert_eq!(other.state, TransferState::Completed);
}

#[tokio::test]
async fn an_occupied_destination_is_never_replaced() {
    let (plan, open) = Plan::deliver(V1).gated();
    let h = Harness::new(vec![plan]).await;
    write_files(&h.destination(70), &[("mine.txt", "keep")]);
    assert!(matches!(
        h.manager.enqueue(h.request(70)).await,
        Err(ManagerError::InvalidDestination { .. })
    ));
    assert!(h.game(70).is_none());
    assert_eq!(read(h.destination(70).join("mine.txt")), "keep");

    // Filled while the download ran: caught again before the swap.
    let job = h.enqueue(71).await;
    h.called(1).await;
    write_files(&h.destination(71), &[("mine.txt", "keep")]);
    open.send_replace(true);
    let job = h.manager.wait(job.id).await.unwrap();

    assert_eq!(job.state, TransferState::Failed);
    assert_eq!(job.error.unwrap().code, "destination.occupied");
    assert_eq!(fs::read_dir(h.destination(71)).unwrap().count(), 1);
    assert_eq!(read(h.destination(71).join("mine.txt")), "keep");
}

#[tokio::test]
async fn an_unknown_provider_persists_nothing() {
    let h = Harness::new(Vec::new()).await;
    let mut request = h.request(70);
    request.driver_key = "other".into();

    assert!(matches!(
        h.manager.enqueue(request).await,
        Err(ManagerError::UnknownProvider(_))
    ));
    assert!(h.game(70).is_none());
    assert!(h.manager.jobs(10).await.unwrap().is_empty());
}
