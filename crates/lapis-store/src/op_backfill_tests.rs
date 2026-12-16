use chrono::Duration;
use lapis_domain::{AchievementDefinition, AchievementProgress, ArtworkImage, ArtworkKind};

use crate::Store;
use crate::test_support::{all_ops, at, game};

/// A database with one of everything synced, as an upgrade finds it.
fn populated(path: &std::path::Path) -> (String, uuid::Uuid) {
    let store = Store::open_as(path, Some("dev")).unwrap();
    let mut entity = game(70);
    let mut image = ArtworkImage::new(ArtworkKind::Poster);
    image.remote_url = Some("http://x/c.png".into());
    image.local_path = Some("cache/c.png".into());
    entity.artwork.images = vec![image];
    let id = store.upsert_game(&entity).unwrap();
    let session = store.start_session(id, "dev", at(0)).unwrap();
    store
        .end_session(session.id, at(0) + Duration::seconds(30))
        .unwrap();
    // Another device's rows are not this device's to write.
    let other = store.start_session(id, "other", at(0)).unwrap();
    store
        .end_session(other.id, at(0) + Duration::seconds(10))
        .unwrap();
    store
        .set_achievements(
            id,
            &[AchievementDefinition {
                api_name: "A".into(),
                name: "A".into(),
                ..Default::default()
            }],
        )
        .unwrap();
    let unlocked = AchievementProgress {
        unlocked_at: Some(at(5)),
        ..Default::default()
    };
    store.record_achievement(id, "A", "dev", &unlocked).unwrap();
    store
        .record_achievement(id, "A", "other", &unlocked)
        .unwrap();
    (store.op_device_id().unwrap(), id)
}

fn forget_the_ops(path: &std::path::Path) {
    let store = Store::open_as(path, Some("dev")).unwrap();
    store
        .lock()
        .execute_batch(
            "DELETE FROM sync_ops; UPDATE sync_clock SET backfilled = 0, wall = 0, counter = 0;",
        )
        .unwrap();
}

#[test]
fn an_empty_database_only_sets_the_flag() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(store.newest_op_seq().unwrap(), 0);
    let flag: i64 = store
        .lock()
        .query_row("SELECT backfilled FROM sync_clock", [], |r| r.get(0))
        .unwrap();
    assert_eq!(flag, 1);
}

#[test]
fn every_synced_value_becomes_an_op_exactly_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    let (device, id) = populated(&path);
    forget_the_ops(&path);

    let store = Store::open_as(&path, Some("dev")).unwrap();
    let ops = all_ops(&store);
    let kinds: Vec<&str> = ops.iter().map(|l| l.op.kind.as_str()).collect();
    assert!(kinds.iter().all(|k| {
        [
            "game",
            "playtime",
            "achievementDefinitions",
            "achievement",
            "session",
        ]
        .contains(k)
    }));
    assert!(
        ops.iter()
            .all(|l| l.op.device_id == device && !l.from_remote)
    );
    assert!(ops.windows(2).all(|p| p[0].op.hlc < p[1].op.hlc));
    let text = serde_json::to_string(&ops.iter().map(|l| &l.op).collect::<Vec<_>>()).unwrap();
    assert!(!text.contains("localPath") && !text.contains("cache/c.png"));
    assert!(
        ops.iter()
            .any(|l| l.op.entity == id.to_string() && l.op.field == "/title")
    );

    let count = |kind: &str| ops.iter().filter(|l| l.op.kind == kind).count();
    assert_eq!(
        (
            count("playtime"),
            count("achievementDefinitions"),
            count("achievement"),
            count("session")
        ),
        (1, 1, 1, 1)
    );
    let seq = store.newest_op_seq().unwrap();
    drop(store);

    let again = Store::open_as(&path, Some("dev")).unwrap();
    assert_eq!(again.newest_op_seq().unwrap(), seq);
}

#[test]
fn config_ops_backfilled_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    {
        let store = Store::open_as(&path, Some("dev")).unwrap();
        store
            .lock()
            .execute(
                "INSERT INTO extension_configs (id, value, updated_at)
                 VALUES ('Example-Presence', '{\"a\":1,\"b/c\":[2],\"\":3}', 'x')",
                [],
            )
            .unwrap();
    }
    let config_ops = |store: &Store| -> Vec<(String, String)> {
        all_ops(store)
            .into_iter()
            .filter(|l| l.op.kind == "extensionConfig")
            .map(|l| (l.op.entity, l.op.field))
            .collect()
    };
    let store = Store::open_as(&path, Some("dev")).unwrap();
    let first = config_ops(&store);
    assert_eq!(first.len(), 2);
    assert!(first.iter().all(|(entity, _)| entity == "example-presence"));
    assert!(first.iter().any(|(_, field)| field == "/b~1c"));
    drop(store);

    let again = Store::open_as(&path, Some("dev")).unwrap();
    assert_eq!(config_ops(&again), first);
}
