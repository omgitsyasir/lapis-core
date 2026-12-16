use chrono::Duration;
use lapis_domain::{
    AchievementDefinition, AchievementProgress, ArtworkImage, ArtworkKind, GameSourceKind,
    TransferJob, TransferKind, TransferState, TransferStep,
};
use serde_json::json;
use uuid::Uuid;

use crate::test_support::{all_ops, at, game, ops_after, pair};
use crate::{Enqueued, Store};

fn count(store: &Store) -> i64 {
    store.newest_op_seq().unwrap()
}

fn image(local: &str) -> ArtworkImage {
    let mut image = ArtworkImage::new(ArtworkKind::Poster);
    image.remote_url = Some("http://x/c.png".into());
    image.local_path = Some(local.to_owned());
    image.thumb_path = Some(format!("{local}.t"));
    image
}

#[test]
fn a_new_game_appends_its_creation_then_one_op_per_field() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let ops = all_ops(&store);
    assert_eq!(ops[0].op.field, "");
    assert_eq!(ops[0].op.value, Some(json!({})));
    assert!(
        ops.iter()
            .all(|l| l.op.kind == "game" && l.op.entity == id.to_string())
    );
    let fields: Vec<&str> = ops.iter().skip(1).map(|l| l.op.field.as_str()).collect();
    assert!(fields.contains(&"/title") && fields.contains(&"/canonicalId"));
    assert!(fields.iter().all(|f| f.starts_with('/')));
    assert!(!fields.contains(&"/configProfiles") && !fields.contains(&"/id"));
}

#[test]
fn an_edit_appends_one_op_per_changed_field_and_an_unchanged_write_none() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let mark = count(&store);

    store
        .upsert_game(&store.game(id).unwrap().unwrap())
        .unwrap();
    assert_eq!(count(&store), mark);

    store
        .edit_game(id, |g| {
            g.title = "Renamed".into();
            Ok(())
        })
        .unwrap();
    assert_eq!(ops_after(&store, mark), [pair("game", "/title")]);
    let last = all_ops(&store).pop().unwrap();
    assert_eq!(last.op.value, Some(json!("Renamed")));

    let mark = count(&store);
    store
        .edit_game(id, |g| {
            g.user.favorite = true;
            g.user.tags = Some(vec!["a".into()]);
            Ok(())
        })
        .unwrap();
    let after = ops_after(&store, mark);
    assert_eq!(after.len(), 2);
    assert!(after.iter().all(|(_, f)| f.starts_with("/user/")));
}

#[test]
fn a_failed_edit_leaves_no_ops() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let mark = count(&store);
    let failed = store.edit_game(id, |g| {
        g.title = "Nope".into();
        Err::<(), _>(crate::StoreError::not_found("game", "x"))
    });
    assert!(failed.is_err());
    assert_eq!(count(&store), mark);
}

#[test]
fn cache_paths_never_reach_an_op_and_a_change_to_them_adds_none() {
    let store = Store::open_in_memory().unwrap();
    let mut with_art = game(70);
    with_art.artwork.images = vec![image("a/1.png")];
    let id = store.upsert_game(&with_art).unwrap();
    let text =
        serde_json::to_string(&all_ops(&store).iter().map(|l| &l.op).collect::<Vec<_>>()).unwrap();
    assert!(!text.contains("localPath") && !text.contains("thumbPath"));
    assert!(text.contains("http://x/c.png"));
    let mark = count(&store);

    store
        .edit_game(id, |g| {
            g.artwork.images = vec![image("b/2.png")];
            Ok(())
        })
        .unwrap();
    assert_eq!(count(&store), mark);
}

#[test]
fn deleting_a_game_appends_a_tombstone_only_when_it_existed() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let mark = count(&store);
    assert!(!store.delete_game(Uuid::new_v4()).unwrap());
    assert_eq!(count(&store), mark);

    assert!(store.delete_game(id).unwrap());
    let ops = all_ops(&store);
    let last = ops.last().unwrap();
    assert_eq!(
        (last.op.kind.as_str(), last.op.field.as_str()),
        ("game", "")
    );
    assert_eq!(last.op.tombstone, Some(true));
    assert_eq!(last.op.value, None);
    assert_eq!(ops.len() as i64, count(&store));
}

#[test]
fn discarding_a_transfer_that_created_the_record_appends_a_tombstone() {
    let store = Store::open_in_memory().unwrap();
    let mut job = TransferJob::new(TransferKind::Depot, GameSourceKind::Depot, "Game", at(1));
    job.destination = Some("/games/70".into());
    job.steps = vec![TransferStep {
        name: "Downloading".into(),
        state: TransferState::Queued,
        progress: None,
    }];
    let (Enqueued::Created(mut job) | Enqueued::AlreadyActive(mut job)) =
        store.enqueue_transfer(&game(70), job).unwrap();
    job.transition_to(TransferState::Cancelled, at(2)).unwrap();
    store.settle_transfer(&job, None).unwrap();
    let mark = count(&store);

    assert!(store.discard_transfer(job.id).unwrap());
    assert_eq!(ops_after(&store, mark), [pair("game", "")]);
}

#[test]
fn ending_a_session_appends_one_playtime_op_and_one_session_op() {
    let store = Store::open_in_memory().unwrap();
    let device = store.op_device_id().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let session = store.start_session(id, &device, at(0)).unwrap();
    let mark = count(&store);
    assert_eq!(count(&store), mark);

    store
        .end_session(session.id, at(0) + Duration::seconds(90))
        .unwrap();
    assert_eq!(
        ops_after(&store, mark),
        [pair("playtime", ""), pair("session", "")]
    );
    let ops = all_ops(&store);
    let playtime = &ops[ops.len() - 2].op;
    assert_eq!(playtime.entity, format!("{id}/{device}"));
    assert_eq!(playtime.value.as_ref().unwrap()["seconds"], 90);
    let op = &ops[ops.len() - 1].op;
    assert_eq!(op.entity, session.id.to_string());
    let value = op.value.as_ref().unwrap();
    assert_eq!(value["gameId"], id.to_string());
    assert_eq!(value["deviceId"], device);
    assert_eq!(value["intervals"].as_array().unwrap().len(), 1);
    assert_eq!(value["estimated"], false);

    // Ending twice counts nothing and adds nothing.
    let mark = count(&store);
    store.end_session(session.id, at(5)).unwrap();
    assert_eq!(count(&store), mark);
}

#[test]
fn abandoned_sessions_and_other_devices_append_nothing() {
    let store = Store::open_in_memory().unwrap();
    let device = store.op_device_id().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let mark = count(&store);

    let lost = store.start_session(id, &device, at(0)).unwrap();
    assert!(store.abandon_session(lost.id).unwrap());
    let other = store.start_session(id, "someone-else", at(0)).unwrap();
    store
        .end_session(other.id, at(0) + Duration::seconds(30))
        .unwrap();
    assert_eq!(count(&store), mark);

    let estimated = store.start_session(id, &device, at(0)).unwrap();
    let closed = store
        .close_session_estimated(estimated.id, at(0), at(0) + Duration::seconds(60))
        .unwrap();
    assert_eq!(closed, crate::Closed::Abandoned);
    assert_eq!(count(&store), mark);
}

#[test]
fn an_estimated_close_that_counts_appends_both_ops() {
    let store = Store::open_in_memory().unwrap();
    let device = store.op_device_id().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let session = store.start_session(id, &device, at(0)).unwrap();
    let mark = count(&store);

    let closed = store
        .close_session_estimated(session.id, at(40), at(55))
        .unwrap();
    assert_eq!(closed, crate::Closed::Counted(40));
    assert_eq!(
        ops_after(&store, mark),
        [pair("playtime", ""), pair("session", "")]
    );
    let last = all_ops(&store).pop().unwrap();
    assert_eq!(last.op.value.unwrap()["estimated"], true);
}

#[test]
fn achievement_progress_appends_for_this_device_only_and_only_on_change() {
    let store = Store::open_in_memory().unwrap();
    let device = store.op_device_id().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let unlocked = AchievementProgress {
        unlocked_at: Some(at(3)),
        ..Default::default()
    };
    let mark = count(&store);

    store
        .record_achievement(id, "ACH", "someone-else", &unlocked)
        .unwrap();
    assert_eq!(count(&store), mark);

    store
        .record_achievement(id, "ACH", &device, &unlocked)
        .unwrap();
    assert_eq!(
        ops_after(&store, mark),
        [pair("achievement", &format!("/devices/{device}"))]
    );
    let op = all_ops(&store).pop().unwrap().op;
    assert_eq!(op.entity, format!("{id}/ACH"));

    let mark = count(&store);
    store
        .record_achievement(id, "ACH", &device, &unlocked)
        .unwrap();
    assert_eq!(count(&store), mark);
}

#[test]
fn definitions_append_once_per_real_change_and_ignore_icon_paths() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();
    let mark = count(&store);
    store.set_achievements(id, &[]).unwrap();
    assert_eq!(count(&store), mark);

    let mut definition = AchievementDefinition {
        api_name: "A".into(),
        name: "First".into(),
        ..Default::default()
    };
    definition.icon = Some(image("icons/a.png"));
    store
        .set_achievements(id, std::slice::from_ref(&definition))
        .unwrap();
    assert_eq!(
        ops_after(&store, mark),
        [pair("achievementDefinitions", "")]
    );
    let value = all_ops(&store).pop().unwrap().op.value.unwrap();
    assert!(!value.to_string().contains("localPath"));
    assert_eq!(value[0]["apiName"], "A");

    let mark = count(&store);
    definition.icon = Some(image("icons/other.png"));
    store
        .set_achievements(id, std::slice::from_ref(&definition))
        .unwrap();
    assert_eq!(count(&store), mark);

    definition.name = "Renamed".into();
    store.set_achievements(id, &[definition]).unwrap();
    assert_eq!(count(&store), mark + 1);
}
