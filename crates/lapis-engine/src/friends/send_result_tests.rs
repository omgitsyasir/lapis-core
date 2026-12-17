//! A failed `friend.send` is logged, at most once a minute and without what it carried.

use lapis_domain::DiagnosticFilter;
use serde_json::json;

use super::dispatch_tests::{friend, send, sends_of};
use super::send_result::Failures;
use super::sidecar_tests::rig;
use crate::test_poll::{eventually, has_code};
use crate::test_remote::settle;
use crate::test_service::Reply;
use crate::user_documents::sink::Audience;

#[tokio::test]
async fn a_failed_send_is_logged_once_without_the_message() {
    let rig = rig().await;
    let error = Reply::Error {
        code: -32000,
        message: "sentinel-answer".to_owned(),
        data: Some(json!({ "code": "friends.unavailable", "retryable": true })),
    };
    rig.sidecar.reply("friend.send", error);
    let other = friend(&rig, &[("a", &["t1"])]);

    for message in [b"sentinel-one", b"sentinel-two"] {
        send(&rig, Audience::User(other.id.clone()), message, None);
    }

    sends_of(&rig, &[b"sentinel-one", b"sentinel-two"], 2).await;
    let logged = || async { has_code(&rig.engine, "friends.transportFailed").await };
    eventually("the failure", logged).await;
    settle().await;
    let all = rig.engine.diagnostics(DiagnosticFilter::default()).await;
    let ours: Vec<String> = all
        .unwrap()
        .into_iter()
        .filter(|d| d.code == "friends.transportFailed")
        .map(|d| d.message)
        .collect();
    assert_eq!(ours.len(), 1, "{ours:?}");
    assert!(ours[0].contains("friends.unavailable"));
    assert!(!ours[0].contains("sentinel"));
    assert!(!ours[0].contains(other.id.as_str()));
    rig.engine.shutdown().await;
}

#[test]
fn one_failure_a_minute_is_logged_and_the_rest_are_counted() {
    let failures = Failures::default();

    assert_eq!(failures.due(0), Some(0));
    assert_eq!(failures.due(1), None);
    assert_eq!(failures.due(59_999), None);
    assert_eq!(failures.due(60_000), Some(2));
    assert_eq!(failures.due(120_000), Some(0));
}
