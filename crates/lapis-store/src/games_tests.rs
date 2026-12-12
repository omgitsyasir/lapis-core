use lapis_domain::{LaunchAction, PlaytimeLedger};

use super::*;
use crate::test_support::{at, game};

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

#[test]
fn a_game_reads_back_as_written() {
    let store = store();
    let mut written = game(70);
    written.state = GameState::Installed;
    written.install_dir = Some("games/hl".into());
    written.install_size_bytes = Some(42);
    written.actions = vec![LaunchAction::primary("Play", "hl.exe")];
    written.actions[0].id = "play".into();
    written.playtime.record_session("pc", at(1), 30);

    let id = store.upsert_game(&written).unwrap();

    assert_eq!(store.game(id).unwrap().unwrap(), written);
    assert_eq!(
        store.game_by_canonical_id(&written.canonical_id).unwrap(),
        Some(written.clone())
    );
    assert_eq!(store.games().unwrap(), [written]);
}

#[test]
fn a_document_from_before_ids_reads_the_same_ids_every_time() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();
    // As 6a wrote it: none of the newer members.
    let old = format!(
        r#"{{"id":"{id}","canonicalId":"steam:70","title":"Game","actions":[
            {{"name":"Play","executable":"a.exe"}},{{"name":"Play","executable":"b.exe"}}]}}"#
    );
    store
        .lock()
        .execute("UPDATE games SET document = ?1", [old])
        .unwrap();

    let read = store.game(id).unwrap().unwrap();
    let ids: Vec<&str> = read.actions.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["play", "play-2"]);
    assert_eq!((&read.version, read.dlc.len()), (&None, 0));
    assert_eq!(store.games().unwrap(), [read]);
}

#[test]
fn upsert_by_canonical_id_keeps_the_record_id() {
    let store = store();
    let first = store.upsert_game(&game(70)).unwrap();

    let mut again = game(70);
    again.title = "Half-Life".into();
    assert_ne!(again.id, first);
    assert_eq!(store.upsert_game(&again).unwrap(), first);

    let games = store.games().unwrap();
    assert_eq!(games.len(), 1);
    assert_eq!((games[0].id, games[0].title.as_str()), (first, "Half-Life"));
}

#[test]
fn a_record_can_change_its_canonical_id() {
    let store = store();
    let mut local = game(1);
    local.canonical_id = CanonicalId::parse("local:half-life").unwrap();
    let id = store.upsert_game(&local).unwrap();

    local.canonical_id = CanonicalId::steam(70);
    assert_eq!(store.upsert_game(&local).unwrap(), id);
    assert_eq!(store.games().unwrap().len(), 1);
}

#[test]
fn upsert_merges_playtime_instead_of_replacing_it() {
    let store = store();
    let mut here = game(70);
    here.playtime.record_session("pc", at(5), 100);
    let id = store.upsert_game(&here).unwrap();

    let mut synced = game(70);
    synced.playtime.record_session("pc", at(2), 40);
    synced.playtime.record_session("deck", at(3), 7);
    store.upsert_game(&synced).unwrap();
    store.upsert_game(&game(70)).unwrap();

    let ledger: PlaytimeLedger = store.game(id).unwrap().unwrap().playtime;
    let mut expected = here.playtime.clone();
    expected.merge(&synced.playtime);
    assert_eq!(ledger, expected);
}

#[test]
fn state_changes_are_checked_against_the_stored_state() {
    let store = store();
    let mut running = game(70);
    running.state = GameState::Running;
    let id = store.upsert_game(&running).unwrap();

    assert!(store.set_game_state(id, GameState::Queued, None).is_err());
    assert!(store.upsert_game(&game(70)).is_err());
    assert_eq!(store.game(id).unwrap().unwrap().state, GameState::Running);

    store
        .set_game_state(id, GameState::Broken, Some("folder is gone"))
        .unwrap();
    let broken = store.game(id).unwrap().unwrap();
    assert_eq!(broken.state, GameState::Broken);
    assert_eq!(broken.state_detail.as_deref(), Some("folder is gone"));

    assert!(matches!(
        store.set_game_state(Uuid::new_v4(), GameState::Installed, None),
        Err(StoreError::NotFound { .. })
    ));
}

#[test]
fn delete_removes_the_game() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();

    assert!(store.delete_game(id).unwrap());
    assert!(!store.delete_game(id).unwrap());
    assert_eq!(store.game(id).unwrap(), None);
}
