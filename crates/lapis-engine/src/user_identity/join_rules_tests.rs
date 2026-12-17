//! Join rules that need no second device.

use lapis_domain::{JoinRequestRecord, OpKind};

use super::join_api::approve_with;
use super::join_api_tests::{is_open, write_request};
use super::join_check::real_code;
use super::test_support::Dev;

#[tokio::test]
async fn two_requests_with_one_code_are_both_refused() {
    let a = Dev::new().await;
    a.engine.create_identity().await.unwrap();
    let (one, two) = (write_request(&a, 1, "x", 1), write_request(&a, 2, "y", 2));
    let inner = a.engine.shared();
    let same = |_: &JoinRequestRecord| "AAAAA-AAAAA".to_owned();
    for id in [&one, &two] {
        let error = approve_with(&inner, id, "AAAAA-AAAAA", &same).unwrap_err();
        assert_eq!(error.code(), "join.codeMismatch");
    }
    // Refusing them is no wrong code of the user: nothing was counted, nothing cancelled.
    assert_eq!(a.engine.join_requests().await.unwrap().len(), 2);
    // With the real codes they differ, and the right one is granted.
    let record_of = |id: &str| {
        let rows = inner.store.identity_ops(OpKind::JoinRequest).unwrap();
        let row = rows.into_iter().find(|r| r.entity == id).unwrap();
        serde_json::from_value::<JoinRequestRecord>(row.value.unwrap()).unwrap()
    };
    let code = real_code(&record_of(&one));
    approve_with(&inner, &one, &code, &real_code).unwrap();
    assert!(is_open(&a, OpKind::JoinGrant, &one));
    assert!(!is_open(&a, OpKind::JoinGrant, &two));
}

#[tokio::test]
async fn joins_need_the_right_state() {
    let a = Dev::new().await;
    for error in [
        a.engine.join_requests().await.unwrap_err(),
        a.engine.approve_join("x", "y").await.unwrap_err(),
        a.engine.reject_join("x").await.unwrap_err(),
    ] {
        assert_eq!(error.code, "identity.none");
    }
    let nothing = a
        .engine
        .complete_join("00000000-0000-4000-8000-000000000001")
        .await;
    assert_eq!(nothing.unwrap_err().code, "identity.joinExpired");
    a.engine.create_identity().await.unwrap();
    assert_eq!(
        a.engine.begin_join().await.unwrap_err().code,
        "identity.exists"
    );
    let ready = a
        .engine
        .complete_join("00000000-0000-4000-8000-000000000001")
        .await;
    assert_eq!(ready.unwrap_err().code, "identity.exists");
}
