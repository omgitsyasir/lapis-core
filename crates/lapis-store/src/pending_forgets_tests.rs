use lapis_domain::{TransportId, UserId, base64url_encode};

use super::{ForgetCause, PendingForget};
use crate::Store;

fn user(byte: u8) -> UserId {
    UserId::from_public_key(&[byte; 32])
}

fn tid(id: &str) -> TransportId {
    TransportId {
        kind: "server".to_owned(),
        id: id.to_owned(),
    }
}

fn forget(id: &str, user_id: &UserId, cause: ForgetCause) -> PendingForget {
    PendingForget {
        transport: tid(id),
        user_id: user_id.clone(),
        cause,
        paired: false,
        lifts_ms: None,
        at_ms: 1,
    }
}

fn held(store: &Store) -> Vec<(String, ForgetCause)> {
    let rows = store.pending_forgets().unwrap();
    rows.into_iter()
        .map(|row| (row.forget.transport.id, row.forget.cause))
        .collect()
}

#[test]
fn a_stronger_cause_replaces_a_weaker_one_and_never_the_other_way() {
    let store = Store::open_in_memory().unwrap();
    let x = user(1);
    let first = [forget("t", &x, ForgetCause::Remove)];
    store.put_pending_forgets(&first).unwrap();
    let old = store.pending_forgets().unwrap()[0].seq;

    let block = [forget("t", &x, ForgetCause::Block)];
    store.put_pending_forgets(&block).unwrap();
    store.put_pending_forgets(&first).unwrap();
    store.forgets_answered(&[old]).unwrap();

    assert_eq!(held(&store), [("t".to_owned(), ForgetCause::Block)]);
}

#[test]
fn accepting_cancels_removals_and_unblocking_cancels_the_block() {
    let store = Store::open_in_memory().unwrap();
    let (x, y) = (user(1), user(2));
    let forgets = [
        forget("t", &x, ForgetCause::Block),
        forget("t", &y, ForgetCause::Theirs),
        forget("u", &y, ForgetCause::Remove),
    ];
    store.put_pending_forgets(&forgets).unwrap();

    store.cancel_pending_removes(&tid("t")).unwrap();
    let left = [
        ("t".to_owned(), ForgetCause::Block),
        ("u".to_owned(), ForgetCause::Remove),
    ];
    assert_eq!(held(&store), left);

    store.unblock_friend(&y).unwrap();
    assert_eq!(held(&store), left);
    store.unblock_friend(&x).unwrap();
    assert_eq!(held(&store), left[1..]);
}

#[test]
fn a_block_takes_over_what_still_waits_for_the_user() {
    let store = Store::open_in_memory().unwrap();
    let x = user(1);
    let mut first = forget("t", &x, ForgetCause::Remove);
    first.lifts_ms = Some(5);
    store.put_pending_forgets(&[first]).unwrap();

    store.block_friend(&x, &[], &[]).unwrap();

    let row = store.pending_forgets().unwrap().remove(0).forget;
    assert_eq!((row.cause, row.lifts_ms), (ForgetCause::Block, None));
}

#[test]
fn an_unreadable_user_is_corrupt() {
    let store = Store::open_in_memory().unwrap();
    let sql = "INSERT INTO pending_forgets
        (transport_kind, transport_id, user_id, cause, paired, at_ms)
        VALUES ('server', 't', ?1, 'remove', 0, 1)";
    let bad = base64url_encode(b"no");
    store.lock().execute(sql, [bad]).unwrap();

    assert!(store.pending_forgets().is_err());
}
