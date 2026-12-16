use chrono::Utc;
use lapis_domain::{AchievementDefinition, ArtworkImage, ArtworkKind, Hlc, OpChange};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::Store;
use crate::test_support::{all_ops, at, game, remote_op};

fn op(device: &str, wall: u64, kind: &str, entity: &str, field: &str, value: Value) -> Value {
    remote_op(
        device,
        Hlc::new(wall, 0),
        kind,
        entity,
        field,
        OpChange::Set(value),
    )
}

/// Ops that create a record at clock 1..3.
fn record(id: Uuid) -> Vec<Value> {
    let entity = id.to_string();
    vec![
        op("a", 1, "game", &entity, "", json!({})),
        op("a", 2, "game", &entity, "/canonicalId", json!("steam:1")),
        op("a", 3, "game", &entity, "/title", json!("One")),
    ]
}

fn playtime(device: &str, wall: u64, id: Uuid, seconds: u64, first: &str, last: &str) -> Value {
    let value =
        json!({"seconds": seconds, "sessions": 1, "firstPlayed": first, "lastPlayed": last});
    op(
        device,
        wall,
        "playtime",
        &format!("{id}/{device}"),
        "",
        value,
    )
}

#[test]
fn playtime_merges_per_device_and_ignores_other_writers() {
    let id = Uuid::new_v4();
    let store = Store::open_in_memory().unwrap();
    store.receive_batch(&record(id)).unwrap();
    let ops = [
        playtime(
            "b",
            10,
            id,
            100,
            "2026-01-02T00:00:00Z",
            "2026-01-03T00:00:00Z",
        ),
        playtime(
            "b",
            11,
            id,
            40,
            "2026-01-01T00:00:00Z",
            "2026-01-02T00:00:00Z",
        ),
        // `c` writing `b`'s entity: invalid, never applied.
        op(
            "c",
            12,
            "playtime",
            &format!("{id}/b"),
            "",
            json!({"seconds": 9999, "sessions": 1}),
        ),
    ];

    let (_, report) = store.receive_batch(&ops).unwrap();

    assert_eq!(report.invalid.len(), 1);
    let b = &store.game(id).unwrap().unwrap().playtime.devices["b"];
    assert_eq!(b.seconds, 100);
    assert_eq!(
        b.first_played.unwrap().to_rfc3339(),
        "2026-01-01T00:00:00+00:00"
    );
    assert_eq!(
        b.last_played.unwrap().to_rfc3339(),
        "2026-01-03T00:00:00+00:00"
    );
}

fn definition(api: &str, name: &str) -> AchievementDefinition {
    AchievementDefinition {
        api_name: api.into(),
        name: name.into(),
        ..AchievementDefinition::default()
    }
}

fn progress(device: &str, wall: u64, id: Uuid, unlocked: Option<&str>) -> Value {
    op(
        device,
        wall,
        "achievement",
        &format!("{id}/ACH"),
        &format!("/devices/{device}"),
        json!({"unlockedAt": unlocked, "current": null, "max": null}),
    )
}

#[test]
fn achievements_union_with_the_earliest_unlock_and_need_no_definition() {
    let id = Uuid::new_v4();
    let store = Store::open_in_memory().unwrap();
    let defs = serde_json::to_value([definition("ACH", "Achievement")]).unwrap();
    let ops = [
        progress("a", 10, id, Some("2026-01-05T00:00:00Z")),
        progress("b", 11, id, Some("2026-01-02T00:00:00Z")),
    ];
    // The progress arrives before the record and its definitions.
    let (_, report) = store.receive_batch(&ops).unwrap();
    assert_eq!(report.deferred, 2);

    let mut rest = record(id);
    rest.push(op(
        "a",
        12,
        "achievementDefinitions",
        &id.to_string(),
        "",
        defs,
    ));
    let (_, report) = store.receive_batch(&rest).unwrap();
    assert_eq!(report.deferred, 0);

    let shown = store.achievements(id).unwrap();
    assert_eq!(
        shown[0].progress.unlocked_at.unwrap().to_rfc3339(),
        "2026-01-02T00:00:00+00:00"
    );
}

#[test]
fn definitions_are_last_writer_wins_and_keep_local_icons_when_equal() {
    let store = Store::open_in_memory_as(Some("me")).unwrap();
    let id = store.upsert_game(&game(1)).unwrap();
    let mut mine = definition("ACH", "Achievement");
    mine.icon = Some(ArtworkImage {
        kind: ArtworkKind::Icon,
        local_path: Some("1/icon.png".into()),
        remote_url: Some("http://x/i.png".into()),
        sort_order: 0,
        title: None,
        thumb_path: None,
        thumb_url: None,
        stream_url: None,
        stream_kind: None,
    });
    store.set_achievements(id, &[mine]).unwrap();
    let ours = all_ops(&store)
        .into_iter()
        .find(|l| l.op.kind == "achievementDefinitions")
        .unwrap();
    let wall = u64::try_from(Utc::now().timestamp_millis()).unwrap() + 10_000;
    let same = op(
        "b",
        wall,
        "achievementDefinitions",
        &id.to_string(),
        "",
        ours.op.value.clone().unwrap(),
    );

    let (_, report) = store.receive_batch(&[same]).unwrap();
    assert!(report.changed_games.is_empty());
    let kept = store.achievement_definition(id, "ACH").unwrap().unwrap();
    assert_eq!(kept.icon.unwrap().local_path.as_deref(), Some("1/icon.png"));

    let other = serde_json::to_value([definition("NEW", "Newer")]).unwrap();
    let newer = op(
        "b",
        wall + 1,
        "achievementDefinitions",
        &id.to_string(),
        "",
        other,
    );
    store.receive_batch(&[newer]).unwrap();
    let names: Vec<String> = store
        .achievements(id)
        .unwrap()
        .into_iter()
        .map(|a| a.definition.api_name)
        .collect();
    assert_eq!(names, ["NEW"]);
}

fn session(device: &str, wall: u64, id: Uuid, game: Uuid, end: &str) -> Value {
    let value = json!({"gameId": game, "deviceId": device, "startedAt": "2026-01-01T00:00:00Z",
        "endedAt": end, "estimated": false, "appId": null,
        "intervals": [["2026-01-01T00:00:00Z", end]]});
    op(device, wall, "session", &id.to_string(), "", value)
}

#[test]
fn sessions_of_other_devices_are_inserted_once_and_never_counted_into_totals() {
    let game_id = Uuid::new_v4();
    let session_id = Uuid::new_v4();
    let store = Store::open_in_memory().unwrap();
    let mut ops = record(game_id);
    ops.push(session(
        "b",
        10,
        session_id,
        game_id,
        "2026-01-01T00:10:00Z",
    ));
    ops.push(session(
        "b",
        11,
        session_id,
        game_id,
        "2026-01-01T00:20:00Z",
    ));

    store.receive_batch(&ops).unwrap();
    store.receive_batch(&ops).unwrap();

    let sessions = store.sessions(game_id).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(
        sessions[0].ended_at.unwrap().to_rfc3339(),
        "2026-01-01T00:20:00+00:00"
    );
    assert!(
        store
            .game(game_id)
            .unwrap()
            .unwrap()
            .playtime
            .devices
            .is_empty()
    );
}

#[test]
fn a_session_row_of_this_device_is_left_as_it_is() {
    let store = Store::open_in_memory_as(Some("me")).unwrap();
    let id = store.upsert_game(&game(1)).unwrap();
    let started = store.start_session(id, "me", at(1)).unwrap();
    store.end_session(started.id, at(31)).unwrap();
    let wall = u64::try_from(Utc::now().timestamp_millis()).unwrap() + 10_000;

    store
        .receive_batch(&[session("me", wall, started.id, id, "2026-01-01T09:00:00Z")])
        .unwrap();

    let kept = store.sessions(id).unwrap();
    assert_eq!(kept[0].ended_at, Some(at(31)));
}

#[test]
fn ops_for_a_record_not_here_wait_and_apply_once_it_arrives() {
    let id = Uuid::new_v4();
    let store = Store::open_in_memory().unwrap();
    let early = playtime(
        "b",
        10,
        id,
        70,
        "2026-01-01T00:00:00Z",
        "2026-01-01T00:00:00Z",
    );

    let (_, report) = store.receive_batch(&[early]).unwrap();
    assert_eq!((report.applied, report.deferred), (0, 1));

    let (_, report) = store.receive_batch(&record(id)).unwrap();
    assert_eq!(report.applied, 4);
    assert_eq!(
        store.game(id).unwrap().unwrap().playtime.devices["b"].seconds,
        70
    );
}
