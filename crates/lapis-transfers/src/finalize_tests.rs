use lapis_domain::{GameState, LaunchAction, TransferState};

use crate::test_support::{Harness, Plan, V1, hash_of};

#[tokio::test]
async fn a_hash_mismatch_reruns_the_provider_on_retry() {
    let wrong = Plan::deliver(&[("game.exe", "torn")]);
    let h = Harness::new(vec![wrong, Plan::deliver(V1)]).await;
    let mut request = h.request(70);
    request.expected_tree_hash = Some(hash_of(V1));
    let job = h.submit(request).await;
    let job = h.manager.wait(job.id).await.unwrap();

    assert_eq!(job.state, TransferState::Failed);
    let error = job.error.clone().unwrap();
    assert_eq!(
        (error.code.as_str(), error.retryable),
        ("tree.mismatch", true)
    );
    assert!(!job.download_completed());
    assert_eq!(h.state(70), GameState::Catalog);

    h.manager.resume(job.id).await.unwrap();
    let job = h.manager.wait(job.id).await.unwrap();
    assert_eq!(job.state, TransferState::Completed);
    assert_eq!((h.fake.calls(), job.attempt), (2, 2));
}

#[tokio::test]
async fn a_delivery_with_lapis_vanilla_is_refused() {
    let planted = Plan::deliver(&[("game.exe", "v1"), (".Lapis-Vanilla/overlay-x.json", "{}")]);
    let h = Harness::new(vec![planted]).await;
    let job = h.install(70).await;

    assert_eq!(job.state, TransferState::Failed);
    let error = job.error.clone().unwrap();
    assert_eq!(error.code, "staging.reserved");
    assert!(!error.retryable);
    assert!(!h.destination(70).exists());
    assert!(h.manager.resume(job.id).await.is_err());
}

#[tokio::test]
async fn an_empty_delivery_is_fetched_again() {
    let h = Harness::new(vec![Plan::deliver(&[]), Plan::deliver(V1)]).await;
    let job = h.install(70).await;
    assert_eq!(job.error.unwrap().code, "staging.empty");

    h.manager.resume(job.id).await.unwrap();
    let job = h.manager.wait(job.id).await.unwrap();
    assert_eq!(job.state, TransferState::Completed);
}

#[tokio::test]
async fn an_action_that_is_not_a_delivered_file_fails_the_transfer() {
    for executable in ["../game.exe", "/abs/game.exe", "missing.exe"] {
        let plan = Plan::deliver(V1).with_actions(vec![LaunchAction::primary("Play", executable)]);
        let h = Harness::new(vec![plan]).await;
        let job = h.install(70).await;

        assert_eq!(job.state, TransferState::Failed, "{executable}");
        let error = job.error.clone().unwrap();
        assert_eq!(error.code, "delivery.invalidAction");
        assert!(!error.retryable);
        assert_eq!(h.state(70), GameState::Catalog);
        assert!(h.game(70).unwrap().actions.is_empty());
        assert!(!h.destination(70).exists());
        assert!(h.manager.resume(job.id).await.is_err());
    }
}
