//! No row that came from a sync instance becomes a friend, a block, a friend token or an
//! identity record, the rows 0.1.0-beta.11 stored before the upgrade included. That release
//! kept ops of kinds it did not know from any instance, unapplied.

use lapis_domain::{FriendField, Hlc, OpChange, OpKind, SyncOp, UserId, VersionVector};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

use super::keys::UserKey;
use super::test_support::Dev;
use crate::{IdentityState, LapisEngine};

const KINDS: [OpKind; 8] = [
    OpKind::UserKey,
    OpKind::DeviceCertificate,
    OpKind::DeviceRevocation,
    OpKind::Profile,
    OpKind::IdentitySettings,
    OpKind::FriendToken,
    OpKind::Invite,
    OpKind::RevokedTokens,
];

/// What anyone with write access to an instance can put there.
fn hostile() -> Vec<Value> {
    let key = UserKey::generate().unwrap();
    let user = key.user_id();
    let other = UserId::from_public_key(&[9; 32]);
    let mut ops: Vec<(OpKind, String, Value)> = vec![
        (
            OpKind::Friend,
            FriendField::State.entity(&user),
            json!("friend"),
        ),
        (
            OpKind::Friend,
            FriendField::Blocked.entity(&other),
            json!(true),
        ),
        (OpKind::UserKey, user.to_string(), json!(key.record(1))),
    ];
    ops.extend(
        KINDS[1..]
            .iter()
            .map(|kind| (*kind, "e".to_owned(), json!({}))),
    );
    (1..)
        .zip(ops)
        .map(|(wall, (kind, entity, value))| {
            let change = OpChange::Set(value);
            let op = SyncOp::local("intruder", Hlc::new(wall, 0), kind, &entity, "", change);
            serde_json::to_value(op).unwrap()
        })
        .collect()
}

/// A row as beta.11 stored a pulled op.
fn stored(db: &Connection, op: &Value, applied: bool, unvetted: Option<bool>) {
    let op: SyncOp = serde_json::from_value(op.clone()).unwrap();
    db.execute(
        "INSERT INTO sync_ops (op_id, hlc, device_id, kind, entity, field, schema, op,
             from_remote, applied, remote_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9, 'plain')",
        params![
            op.op_id,
            op.hlc.to_string(),
            op.device_id,
            op.kind,
            op.entity,
            op.field,
            op.schema,
            serde_json::to_string(&op).unwrap(),
            applied,
        ],
    )
    .unwrap();
    if let Some(unvetted) = unvetted {
        db.execute(
            "UPDATE sync_ops SET unvetted = ?1 WHERE op_id = ?2",
            params![unvetted, op.op_id],
        )
        .unwrap();
    }
}

/// Stops `dev`, puts its database back to beta.11's schema, lets `beta11` write to it and
/// opens it again with this build.
async fn upgrade(dev: Dev, beta11: impl FnOnce(&Connection)) -> Dev {
    let Dev {
        bed,
        engine,
        secrets,
        id,
    } = dev;
    engine.shutdown().await;
    {
        let db = Connection::open(bed.path("data/records.db")).unwrap();
        db.execute_batch(
            "ALTER TABLE sync_ops DROP COLUMN unvetted;
             ALTER TABLE sync_remote_state DROP COLUMN private_skipped;
             DROP TABLE friend_fields;
             DROP TABLE pending_forgets;
             PRAGMA user_version = 25;",
        )
        .unwrap();
        beta11(&db);
    }
    let mut config = bed.config();
    config.secret_store = secrets.clone();
    let (engine, _) = LapisEngine::open(config).await.unwrap();
    Dev {
        bed,
        engine,
        secrets,
        id,
    }
}

async fn assert_nothing_of_theirs(engine: &LapisEngine) {
    let store = engine.shared().store.clone();
    assert!(store.friend_records().unwrap().is_empty());
    for kind in KINDS {
        assert!(
            store.identity_all_versions(kind).unwrap().is_empty(),
            "{kind:?}"
        );
    }
    assert_eq!(engine.identity().await.unwrap(), IdentityState::None);
    let exported = engine
        .export_changes(VersionVector::new(), None)
        .await
        .unwrap();
    assert!(exported.ops.iter().all(|op| op["deviceId"] != "intruder"));
}

#[tokio::test]
async fn rows_beta11_pulled_and_later_pulls_make_no_friend_and_no_identity() {
    let ops = hostile();
    let dev = upgrade(Dev::new().await, |db| {
        // Friend kinds were unknown to beta.11 and unapplied; identity kinds were applied.
        for op in &ops {
            stored(db, op, op["kind"] != "friend", None);
        }
    })
    .await;
    assert_nothing_of_theirs(&dev.engine).await;

    let store = dev.engine.shared().store.clone();
    store.receive_pulled("plain", &ops).unwrap();
    store.apply_pending().unwrap();
    assert_nothing_of_theirs(&dev.engine).await;

    // The host's own door refuses them the same way.
    let mut batch = dev
        .engine
        .export_changes(VersionVector::new(), None)
        .await
        .unwrap();
    batch.ops = ops;
    dev.engine.apply_changes(batch).await.unwrap();
    assert_nothing_of_theirs(&dev.engine).await;
}

#[tokio::test]
async fn an_unvetted_user_key_beside_ours_does_not_count() {
    let dev = Dev::new().await;
    let state = dev.engine.create_identity().await.unwrap();
    let ops = hostile();
    let theirs = ops.iter().find(|op| op["kind"] == "userKey").unwrap();
    let db = Connection::open(dev.bed.path("data/records.db")).unwrap();
    stored(&db, theirs, true, Some(true));
    assert_eq!(dev.engine.identity().await.unwrap(), state);
}
