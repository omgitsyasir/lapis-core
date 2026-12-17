use lapis_domain::{FriendState, OpKind};

use super::super::records::load;
use super::super::support_tests::{Other, ready, view};
use super::{load_revoked, revoke, token_for};
use crate::user_identity::test_support::Dev;

/// The id of the token for a new friend.
fn issue(dev: &Dev) -> String {
    let other = Other::new();
    other.add(dev, FriendState::Friend, &[]);
    let inner = dev.engine.shared();
    let record = || load(&inner.store, &other.id).unwrap().unwrap();
    let first = token_for(&inner, &view(dev), &record()).unwrap();
    // The one held is given again.
    assert_eq!(token_for(&inner, &view(dev), &record()).unwrap(), first);
    record().token_for_them.unwrap()
}

fn listed(dev: &Dev) -> Vec<String> {
    let store = &dev.engine.shared().store;
    load_revoked(store, &view(dev)).unwrap().unwrap().0.ids
}

#[tokio::test]
async fn revoked_tokens_over_a_year_old_leave_the_list() {
    let (dev, clock) = ready().await;
    let (old, young) = (issue(&dev), issue(&dev));
    revoke(&dev.engine.shared(), &view(&dev), &old).unwrap();
    assert_eq!(listed(&dev), std::slice::from_ref(&old));
    revoke(&dev.engine.shared(), &view(&dev), &young).unwrap();
    assert_eq!(listed(&dev), [old, young]);
    let versions = dev
        .engine
        .shared()
        .store
        .identity_ops(OpKind::RevokedTokens);
    assert_eq!(versions.unwrap().len(), 1, "one list, for this user");

    clock.advance_ms(366 * 24 * 60 * 60 * 1000);
    let fresh = issue(&dev);
    revoke(&dev.engine.shared(), &view(&dev), &fresh).unwrap();

    assert_eq!(listed(&dev), [fresh]);
}
