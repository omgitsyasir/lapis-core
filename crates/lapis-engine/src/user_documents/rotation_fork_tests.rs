//! One key rotated two ways: by two devices that had not heard of each other, or by someone
//! else who holds the old key. A device that holds a key a rotation names keeps it and reports
//! the conflict once; a device that holds the old key joins through whichever the user picks.

use lapis_domain::{DiagnosticFilter, OpKind};

use super::signed_kinds_cases_tests::{statement, write};
use crate::user_identity::IdentityState;
use crate::user_identity::keys::{UserKey, load_user_key};
use crate::user_identity::test_support::{Dev, PASSPHRASE, carry, exchange, pair};
use crate::user_identity::view::IdentityView;
use crate::{LapisEngine, ProfileInput};

fn view(dev: &Dev) -> IdentityView {
    let inner = dev.engine.shared();
    IdentityView::load(&inner.store, &*dev.secrets)
        .unwrap()
        .unwrap()
}

async fn user_id(engine: &LapisEngine) -> String {
    match engine.identity().await.unwrap() {
        IdentityState::Ready { user_id, .. } => user_id.to_string(),
        IdentityState::None => String::new(),
    }
}

async fn conflicts_reported(dev: &Dev) -> usize {
    let noted = dev.engine.diagnostics(DiagnosticFilter::default()).await;
    noted
        .unwrap()
        .iter()
        .filter(|d| d.code == "identity.rotationConflict")
        .count()
}

fn identity_ops(dev: &Dev) -> usize {
    let store = &dev.engine.shared().store;
    let kinds = lapis_domain::Dataset::Identity.kinds();
    kinds
        .iter()
        .map(|kind| store.identity_all_versions(*kind).unwrap().len())
        .sum()
}

fn named(name: &str) -> ProfileInput {
    ProfileInput {
        display_name: name.to_owned(),
        ..ProfileInput::default()
    }
}

/// `a` rotates `times` times and `b` once, neither hearing of the other. Returns both keys.
async fn rotate_apart(a: &Dev, b: &Dev, times: usize) -> (String, String) {
    for _ in 0..times {
        a.engine.rotate_user_key().await.unwrap();
    }
    b.engine.rotate_user_key().await.unwrap();
    let (first, second) = (user_id(&a.engine).await, user_id(&b.engine).await);
    assert!(!first.is_empty() && !second.is_empty() && first != second);
    (first, second)
}

/// Both keep their own key, say so once and add nothing however often they exchange.
async fn both_keep_their_key(a_hears_first: bool, a_rotations: usize) {
    let (a, b) = pair().await;
    a.engine.set_profile(named("Ada")).await.unwrap();
    exchange(&a.engine, &b.engine).await;
    let (ours, theirs) = rotate_apart(&a, &b, a_rotations).await;

    let (from, to) = if a_hears_first { (&b, &a) } else { (&a, &b) };
    carry(&from.engine, &to.engine).await;
    carry(&to.engine, &from.engine).await;
    exchange(&a.engine, &b.engine).await;

    for (dev, key) in [(&a, &ours), (&b, &theirs)] {
        assert_eq!(&user_id(&dev.engine).await, key);
        assert!(dev.has_key());
        assert_eq!(view(dev).skipped, 0);
        assert_eq!(conflicts_reported(dev).await, 1);
    }

    // New identity ops on each side are merged without another report or any growth.
    a.engine.set_profile(named("Ada A")).await.unwrap();
    b.engine.set_profile(named("Ada B")).await.unwrap();
    exchange(&a.engine, &b.engine).await;
    let held = (identity_ops(&a), identity_ops(&b));
    exchange(&a.engine, &b.engine).await;
    assert_eq!((identity_ops(&a), identity_ops(&b)), held);
    for (dev, key, name) in [(&a, &ours, "Ada A"), (&b, &theirs, "Ada B")] {
        assert_eq!(&user_id(&dev.engine).await, key);
        let mine = dev.engine.my_documents().await.unwrap();
        assert_eq!(mine.profile.unwrap().display_name, name);
        assert_eq!(view(dev).skipped, 0);
        assert_eq!(conflicts_reported(dev).await, 1);
    }
}

#[tokio::test]
async fn a_fork_keeps_both_keys_when_the_first_hears_of_the_other_first() {
    both_keep_their_key(true, 1).await;
}

#[tokio::test]
async fn a_fork_keeps_both_keys_when_the_second_hears_of_the_other_first() {
    both_keep_their_key(false, 1).await;
}

#[tokio::test]
async fn a_fork_keeps_a_key_that_was_rotated_onward() {
    both_keep_their_key(true, 2).await;
}

/// A third device, still on the old key, is revoked and joins through the one picked.
async fn third_device_joins(through_second: bool) {
    let (a, b) = pair().await;
    let c = Dev::new().await;
    let kit = a.engine.export_recovery_kit(PASSPHRASE.into()).await;
    c.engine
        .restore_identity(kit.unwrap().text, PASSPHRASE.into())
        .await
        .unwrap();
    exchange(&a.engine, &c.engine).await;
    exchange(&a.engine, &b.engine).await;
    let (ours, theirs) = rotate_apart(&a, &b, 1).await;
    exchange(&a.engine, &b.engine).await;
    let (picked, key) = if through_second {
        (&b, theirs)
    } else {
        (&a, ours)
    };

    carry(&picked.engine, &c.engine).await;
    assert_eq!(c.engine.identity().await.unwrap(), IdentityState::None);
    assert!(!c.has_key());
    let error = c.engine.my_documents().await.unwrap_err();
    assert_eq!(error.code, "identity.revoked");

    let request = c.engine.begin_join().await.unwrap();
    carry(&c.engine, &picked.engine).await;
    picked
        .engine
        .approve_join(&request.request_id, &request.code)
        .await
        .unwrap();
    carry(&picked.engine, &c.engine).await;
    exchange(&picked.engine, &c.engine).await;
    assert_eq!(user_id(&c.engine).await, key);
    assert_eq!(user_id(&picked.engine).await, key);
    assert_eq!(view(&c).skipped, 0);
}

#[tokio::test]
async fn a_third_device_is_revoked_and_joins_through_the_first_successor() {
    third_device_joins(false).await;
}

#[tokio::test]
async fn a_third_device_is_revoked_and_joins_through_the_second_successor() {
    third_device_joins(true).await;
}

#[tokio::test]
async fn a_backdated_competing_statement_does_not_take_the_key() {
    // `thief` holds the old key and has write access to the identity dataset.
    let (a, thief) = pair().await;
    let old = load_user_key(&*a.secrets).unwrap().unwrap();
    a.engine.rotate_user_key().await.unwrap();
    let ours = load_user_key(&*a.secrets).unwrap().unwrap();

    // Signed with a version older than any real one.
    let evil = UserKey::generate().unwrap();
    let forged = serde_json::to_value(statement(&old, &evil, &evil, 1)).unwrap();
    let record = serde_json::to_value(evil.record(1)).unwrap();
    let evil_id = evil.user_id().to_string();
    write(&thief, OpKind::UserKey, &evil_id, record);
    write(&thief, OpKind::KeyRotation, old.user_id().as_str(), forged);
    exchange(&a.engine, &thief.engine).await;

    let held = load_user_key(&*a.secrets).unwrap().unwrap();
    assert_eq!(held.public(), ours.public());
    assert_eq!(user_id(&a.engine).await, ours.user_id().to_string());
    assert!(a.engine.my_documents().await.is_ok());
    assert_eq!(view(&a).skipped, 0);
    assert_eq!(conflicts_reported(&a).await, 1);
}
