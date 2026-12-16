use lapis_domain::{
    CompletionStatus, EffectiveDetails, LaunchAction, MediaOverride, PlaytimeLedger, UserDetails,
};

use super::*;
use crate::StoreError;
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
        .execute("UPDATE game_records SET document = ?1", [old])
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

fn user() -> UserDetails {
    UserDetails {
        tags: Some(vec![]),
        favorite: true,
        completion_status: CompletionStatus::Beaten,
        cover: Some(MediaOverride::Local {
            path: "x/user/a.png".into(),
            size_bytes: None,
        }),
        ..Default::default()
    }
}

#[test]
fn user_details_read_back_everywhere() {
    let store = store();
    let mut written = game(70);
    written.user = user();
    let id = store.upsert_game(&written).unwrap();

    assert_eq!(store.game(id).unwrap().unwrap().user, user());
    let by_cid = store.game_by_canonical_id(&written.canonical_id).unwrap();
    assert_eq!(by_cid.unwrap().user, user());
    assert_eq!(store.games().unwrap()[0].user, user());
}

#[test]
fn a_document_without_user_reads_the_default() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();
    let old = format!(r#"{{"id":"{id}","canonicalId":"steam:70","title":"Game"}}"#);
    store
        .lock()
        .execute("UPDATE game_records SET document = ?1", [old])
        .unwrap();

    assert_eq!(
        store.game(id).unwrap().unwrap().user,
        UserDetails::default()
    );
}

#[test]
fn effective_is_never_persisted() {
    let store = store();
    let mut written = game(70);
    written.effective.title = "derived".into();
    let id = store.upsert_game(&written).unwrap();

    let document: String = store
        .lock()
        .query_row("SELECT document FROM game_records", [], |row| row.get(0))
        .unwrap();
    let stored: serde_json::Value = serde_json::from_str(&document).unwrap();
    assert!(stored.get("effective").is_none() && stored.get("capabilities").is_none());
    let read = store.game(id).unwrap().unwrap();
    assert_eq!(read.effective, EffectiveDetails::default());
}

#[test]
fn edit_game_keeps_user_details() {
    let store = store();
    let mut written = game(70);
    written.user = user();
    let id = store.upsert_game(&written).unwrap();

    store
        .edit_game(id, |game| {
            game.title = "Renamed".into();
            Ok(())
        })
        .unwrap();

    let read = store.game(id).unwrap().unwrap();
    assert_eq!((read.title.as_str(), read.user), ("Renamed", user()));
}

#[test]
fn canonical_lookups_pick_the_smallest_id_when_two_records_share_one() {
    let store = Store::open_in_memory().unwrap();
    let insert = |id: &str| {
        let document = format!(r#"{{"id":"{id}","canonicalId":"steam:9","title":"T"}}"#);
        store
            .lock()
            .execute(
                "INSERT INTO game_records (id, canonical_id, title, document, created_at,
                     updated_at) VALUES (?1, 'steam:9', 'T', ?2, 'c', 'u')",
                rusqlite::params![id, document],
            )
            .unwrap();
    };
    insert("00000000-0000-4000-8000-000000000002");
    insert("00000000-0000-4000-8000-000000000001");

    let found = store
        .game_by_canonical_id(&lapis_domain::CanonicalId::steam(9))
        .unwrap()
        .unwrap();
    assert_eq!(found.id.to_string(), "00000000-0000-4000-8000-000000000001");
    let by_canonical = store
        .write(|tx| crate::game_rows::find_record(tx, "steam:9", uuid::Uuid::new_v4()))
        .unwrap()
        .unwrap();
    assert_eq!(
        by_canonical.0.to_string(),
        "00000000-0000-4000-8000-000000000001"
    );
}
