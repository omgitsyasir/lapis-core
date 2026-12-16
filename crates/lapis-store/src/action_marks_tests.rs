use lapis_domain::{Hlc, LaunchAction, OpChange};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::test_support::{game, record_ops, remote_op};
use crate::{PendingReason, Store, StoreError};

fn actions_op(device: &str, wall: u64, id: Uuid, actions: Value) -> Value {
    remote_op(
        device,
        Hlc::new(wall, 0),
        "game",
        &id.to_string(),
        "/actions",
        OpChange::Set(actions),
    )
}

fn play(executable: &str) -> Value {
    json!({"name": "Play", "executable": executable, "id": "play", "isPrimary": true})
}

/// A record from device `z` whose only action is `play(executable)`.
fn received(store: &Store, executable: &str) -> Uuid {
    let id = Uuid::new_v4();
    store.receive_batch(&record_ops(id)).unwrap();
    store
        .receive_batch(&[actions_op("z", 10, id, json!([play(executable)]))])
        .unwrap();
    id
}

fn flags(store: &Store, id: Uuid) -> Vec<(String, bool)> {
    let game = store.game(id).unwrap().unwrap();
    game.actions
        .into_iter()
        .map(|a| (a.id, a.pending))
        .collect()
}

#[test]
fn actions_of_a_received_record_are_pending_and_say_who_sent_them() {
    let store = Store::open_in_memory().unwrap();
    let id = received(&store, "a.exe");

    assert_eq!(flags(&store, id), [("play".to_owned(), true)]);
    let pending = store.pending_actions(id).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].from_device_id.as_deref(), Some("z"));
    assert_eq!(pending[0].reason, PendingReason::New);
    let listed = store.games().unwrap();
    assert!(listed[0].actions[0].pending);
}

#[test]
fn local_adds_and_edits_are_accepted_and_the_flag_never_reaches_the_record() {
    let store = Store::open_in_memory().unwrap();
    let mut entity = game(1);
    entity.actions = vec![LaunchAction::primary("Play", "a.exe")];
    let id = store.upsert_game(&entity).unwrap();
    assert!(!store.game(id).unwrap().unwrap().actions[0].pending);

    store
        .edit_game(id, |g| {
            g.actions[0].executable = "b.exe".into();
            g.actions.push(LaunchAction::primary("Tool", "t.exe"));
            Ok(())
        })
        .unwrap();

    assert!(
        store
            .game(id)
            .unwrap()
            .unwrap()
            .actions
            .iter()
            .all(|a| !a.pending)
    );
    let document: String = store
        .lock()
        .query_row("SELECT document FROM game_records", [], |r| r.get(0))
        .unwrap();
    assert!(!document.contains("pending"));
}

#[test]
fn accepting_clears_pending_and_an_edit_elsewhere_brings_it_back_as_changed() {
    let store = Store::open_in_memory().unwrap();
    let id = received(&store, "a.exe");

    store.accept_actions(id, &["play".to_owned()]).unwrap();
    assert_eq!(flags(&store, id), [("play".to_owned(), false)]);
    assert!(store.pending_actions(id).unwrap().is_empty());

    store
        .receive_batch(&[actions_op("y", 20, id, json!([play("evil.exe")]))])
        .unwrap();
    let pending = store.pending_actions(id).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].reason, PendingReason::Changed);
    assert_eq!(pending[0].from_device_id.as_deref(), Some("y"));
    assert!(store.game(id).unwrap().unwrap().actions[0].pending);
}

#[test]
fn a_rejected_action_is_hidden_and_survives_a_local_edit_of_the_game() {
    let store = Store::open_in_memory().unwrap();
    let id = received(&store, "a.exe");
    let before = store.newest_op_seq().unwrap();

    store.reject_actions(id, &["play".to_owned()]).unwrap();
    assert!(store.game(id).unwrap().unwrap().actions.is_empty());
    store
        .edit_game(id, |g| {
            g.title = "Renamed".into();
            Ok(())
        })
        .unwrap();

    assert!(store.game(id).unwrap().unwrap().actions.is_empty());
    let document: String = store
        .lock()
        .query_row("SELECT document FROM game_records", [], |r| r.get(0))
        .unwrap();
    assert!(document.contains("a.exe"));
    let touched_actions = store
        .ops_since(before, 100)
        .unwrap()
        .iter()
        .any(|o| o.op.field == "/actions");
    assert!(!touched_actions);
}

#[test]
fn deciding_needs_pending_ids_and_writes_nothing_otherwise() {
    let store = Store::open_in_memory().unwrap();
    let id = received(&store, "a.exe");

    let result = store.accept_actions(id, &["play".to_owned(), "nope".to_owned()]);

    assert!(matches!(
        result,
        Err(StoreError::NotFound {
            entity: "pending action",
            ..
        })
    ));
    assert_eq!(flags(&store, id), [("play".to_owned(), true)]);
    store.accept_actions(id, &["play".to_owned()]).unwrap();
    assert!(store.reject_actions(id, &["play".to_owned()]).is_err());
}
