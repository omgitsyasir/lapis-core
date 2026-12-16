use chrono::Utc;
use lapis_domain::{ArtworkImage, ArtworkKind, GameState, Hlc, OpChange};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::Store;
use crate::test_support::{all_ops, game, remote_op};

fn set(device: &str, wall: u64, id: Uuid, field: &str, value: Value) -> Value {
    let hlc = Hlc::new(wall, 0);
    remote_op(
        device,
        hlc,
        "game",
        &id.to_string(),
        field,
        OpChange::Set(value),
    )
}

fn delete(device: &str, wall: u64, id: Uuid) -> Value {
    remote_op(
        device,
        Hlc::new(wall, 0),
        "game",
        &id.to_string(),
        "",
        OpChange::Tombstone,
    )
}

/// A record created by device `a` at 10..12.
fn record(id: Uuid) -> Vec<Value> {
    vec![
        set("a", 10, id, "", json!({})),
        set("a", 11, id, "/canonicalId", json!("steam:1")),
        set("a", 12, id, "/title", json!("One")),
    ]
}

fn title(store: &Store, id: Uuid) -> Option<String> {
    store.game(id).unwrap().map(|game| game.title)
}

#[test]
fn the_greatest_clock_wins_each_field_and_a_tie_goes_to_the_greater_device() {
    let id = Uuid::new_v4();
    let store = Store::open_in_memory().unwrap();
    let mut ops = record(id);
    ops.push(set("b", 13, id, "/title", json!("From b")));
    ops.push(set("a", 13, id, "/title", json!("From a")));
    ops.push(set("a", 14, id, "/user/favorite", json!(true)));
    ops.push(set("b", 9, id, "/user/favorite", json!(false)));
    ops.push(set("b", 15, id, "/user/hidden", json!(false)));

    let (_, report) = store.receive_batch(&ops).unwrap();

    assert_eq!(report.applied, 8);
    assert_eq!(title(&store, id).as_deref(), Some("From b"));
    assert!(store.game(id).unwrap().unwrap().user.favorite);
    assert!(report.changed_games.contains(&id));
}

#[test]
fn a_delete_beats_older_ops_and_hides_newer_ones_until_a_later_create() {
    let id = Uuid::new_v4();
    let store = Store::open_in_memory().unwrap();
    let mut ops = record(id);
    ops.push(delete("b", 20, id));
    ops.push(set("a", 25, id, "/user/favorite", json!(true)));
    let (_, report) = store.receive_batch(&ops).unwrap();
    assert!(store.game(id).unwrap().is_none());
    assert!(report.removed_games.is_empty());

    let create = set(
        "b",
        30,
        id,
        "",
        json!({"canonicalId": "steam:1", "title": "Back"}),
    );
    store.receive_batch(&[create]).unwrap();
    let back = store.game(id).unwrap().unwrap();
    assert_eq!(back.title, "Back");
    assert!(
        back.user.favorite,
        "the field op newer than the delete shows again"
    );
}

#[test]
fn a_received_delete_removes_a_game_not_installed_and_a_create_brings_its_history_back() {
    let store = Store::open_in_memory_as(Some("me")).unwrap();
    let id = store.upsert_game(&game(1)).unwrap();
    let session = store
        .start_session(id, "me", crate::test_support::at(1))
        .unwrap();
    store
        .end_session(session.id, crate::test_support::at(59))
        .unwrap();
    assert_eq!(store.sessions(id).unwrap().len(), 1);

    let wall = u64::try_from(Utc::now().timestamp_millis()).unwrap() + 10_000;
    let (_, report) = store.receive_batch(&[delete("b", wall, id)]).unwrap();
    assert!(report.removed_games.contains(&id));
    assert!(store.game(id).unwrap().is_none());

    let create = set(
        "b",
        wall + 10,
        id,
        "",
        json!({"canonicalId": "steam:1", "title": "Again"}),
    );
    store.receive_batch(&[create]).unwrap();
    assert_eq!(store.sessions(id).unwrap().len(), 1);
    let again = store.game(id).unwrap().unwrap();
    assert_eq!(again.playtime.devices["me"].seconds, 58);
}

#[test]
fn a_received_delete_of_an_installed_game_is_answered_by_a_create() {
    let store = Store::open_in_memory_as(Some("me")).unwrap();
    let mut installed = game(1);
    installed.state = GameState::Installed;
    let id = store.upsert_game(&installed).unwrap();
    let before = all_ops(&store).len();
    let wall = u64::try_from(Utc::now().timestamp_millis()).unwrap() + 10_000;

    let (_, report) = store.receive_batch(&[delete("b", wall, id)]).unwrap();

    assert_eq!(report.kept_deletes, vec![id]);
    assert!(report.removed_games.is_empty());
    assert!(store.game(id).unwrap().is_some());
    let ops = all_ops(&store);
    assert_eq!(ops.len(), before + 2, "the received delete and one create");
    let create = ops.last().unwrap();
    assert_eq!(
        (create.op.kind.as_str(), create.op.field.as_str()),
        ("game", "")
    );
    assert_eq!(create.op.value.as_ref().unwrap()["title"], "Game 1");

    // Applying again, or the same delete again, does nothing more.
    store.receive_batch(&[delete("b", wall, id)]).unwrap();
    assert_eq!(all_ops(&store).len(), before + 2);
}

#[test]
fn cache_paths_survive_a_received_value_that_differs_only_in_them() {
    let store = Store::open_in_memory_as(Some("me")).unwrap();
    let mut entity = game(1);
    entity.artwork.images.push(ArtworkImage {
        kind: ArtworkKind::Poster,
        local_path: Some("1/cover.png".into()),
        remote_url: Some("http://x/c.png".into()),
        sort_order: 0,
        title: None,
        thumb_path: Some("1/thumb.png".into()),
        thumb_url: None,
        stream_url: None,
        stream_kind: None,
    });
    let id = store.upsert_game(&entity).unwrap();
    let logged = all_ops(&store);
    let artwork = logged.iter().find(|l| l.op.field == "/artwork").unwrap();
    let stripped = artwork.op.value.clone().unwrap();
    assert!(!stripped.to_string().contains("localPath"));
    let wall = u64::try_from(Utc::now().timestamp_millis()).unwrap() + 10_000;

    let (_, report) = store
        .receive_batch(&[set("b", wall, id, "/artwork", stripped)])
        .unwrap();

    assert!(report.changed_games.is_empty());
    let kept = store.game(id).unwrap().unwrap();
    assert_eq!(
        kept.artwork.images[0].local_path.as_deref(),
        Some("1/cover.png")
    );
}

#[test]
fn an_invalid_value_is_dropped_and_reported_and_the_rest_applies() {
    let id = Uuid::new_v4();
    let store = Store::open_in_memory().unwrap();
    store.receive_batch(&record(id)).unwrap();
    let ops = [
        set("b", 13, id, "/user/favorite", json!("yes")),
        set("b", 14, id, "/user/hidden", json!(true)),
        set("b", 15, id, "/title", json!("   ")),
    ];

    let (_, report) = store.receive_batch(&ops).unwrap();

    let mut dropped: Vec<&str> = report.dropped.iter().map(|d| d.field.as_str()).collect();
    dropped.sort_unstable();
    assert_eq!(dropped, ["/title", "/user/favorite"]);
    let stored = store.game(id).unwrap().unwrap();
    assert_eq!(stored.title, "One");
    assert!(stored.user.hidden);
    assert_eq!(
        report.applied, 3,
        "an op is applied even when its value is refused"
    );
}

#[test]
fn a_record_without_its_title_waits_for_it() {
    let id = Uuid::new_v4();
    let store = Store::open_in_memory().unwrap();
    let ops = &record(id)[..2];

    let (_, report) = store.receive_batch(ops).unwrap();
    assert!(report.waiting_games.contains(&id));
    assert!(store.game(id).unwrap().is_none());

    store.receive_batch(&[record(id)[2].clone()]).unwrap();
    assert_eq!(title(&store, id).as_deref(), Some("One"));
}

#[test]
fn applying_appends_no_op_of_its_own() {
    let id = Uuid::new_v4();
    let store = Store::open_in_memory().unwrap();
    let ops = record(id);
    store.receive_batch(&ops).unwrap();
    assert_eq!(all_ops(&store).len(), ops.len());

    store.edit_game(id, |_| Ok(())).unwrap();
    assert_eq!(
        all_ops(&store).len(),
        ops.len(),
        "an unchanged local write appends nothing"
    );
}

#[test]
fn a_received_media_reference_becomes_a_local_override_and_a_bare_local_is_dropped() {
    let id = Uuid::new_v4();
    let store = Store::open_in_memory().unwrap();
    let blob = "ab".repeat(32);
    let mut ops = record(id);
    let reference = json!({"blob": blob, "sizeBytes": 5, "mediaType": "image/jpeg"});
    ops.push(set("a", 13, id, "/user/cover", reference));
    ops.push(set(
        "a",
        14,
        id,
        "/user/logo",
        json!({"kind": "local", "path": "x/user/y.png", "sizeBytes": 1}),
    ));

    let (_, report) = store.receive_batch(&ops).unwrap();

    let game = store.game(id).unwrap().unwrap();
    let cover = serde_json::to_value(&game.user.cover).unwrap();
    assert_eq!(
        cover,
        json!({"kind": "local", "path": format!("{id}/user/{blob}.jpg"), "sizeBytes": 5})
    );
    assert!(game.user.logo.is_none());
    assert!(report.media_changed.contains(&id));
    assert_eq!(report.dropped.len(), 1);
    assert_eq!(report.dropped[0].field, "/user/logo");
    // The reference matches what a local write of that override would emit: no echo.
    let before = all_ops(&store).len();
    store.edit_game(id, |_| Ok(())).unwrap();
    assert_eq!(all_ops(&store).len(), before);
}
