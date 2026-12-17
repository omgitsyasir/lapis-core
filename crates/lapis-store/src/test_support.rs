use chrono::{DateTime, TimeZone, Utc};
use lapis_domain::{CanonicalId, GameEntity};

pub(crate) fn at(second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, second).unwrap()
}

/// A new entity (fresh id) for Steam app `app_id`.
pub(crate) fn game(app_id: u64) -> GameEntity {
    GameEntity::new(CanonicalId::steam(app_id), format!("Game {app_id}"))
}

/// Every op of the store, oldest first.
pub(crate) fn all_ops(store: &crate::Store) -> Vec<crate::LoggedOp> {
    store.ops_since(0, 2000).unwrap()
}

/// `kind entity-or-id field` of the ops after `after_seq`, as short strings for asserts.
pub(crate) fn ops_after(store: &crate::Store, after_seq: i64) -> Vec<(String, String)> {
    store
        .ops_since(after_seq, 2000)
        .unwrap()
        .into_iter()
        .map(|logged| (logged.op.kind, logged.op.field))
        .collect()
}

pub(crate) fn pair(kind: &str, field: &str) -> (String, String) {
    (kind.to_owned(), field.to_owned())
}

/// A received op as the JSON that travels: `kind` may be any text.
pub(crate) fn remote_op(
    device: &str,
    hlc: lapis_domain::Hlc,
    kind: &str,
    entity: &str,
    field: &str,
    change: lapis_domain::OpChange,
) -> serde_json::Value {
    let mut op = lapis_domain::SyncOp::local(
        device,
        hlc,
        lapis_domain::OpKind::Game,
        entity,
        field,
        change,
    );
    op.kind = kind.to_owned();
    serde_json::to_value(op).unwrap()
}

/// The ops of `store` as the JSON that travels.
pub(crate) fn ops_json(store: &crate::Store) -> Vec<serde_json::Value> {
    all_ops(store)
        .into_iter()
        .map(|logged| serde_json::to_value(logged.op).unwrap())
        .collect()
}

fn rows(store: &crate::Store, sql: &str) -> serde_json::Value {
    use rusqlite::types::ValueRef;
    let conn = store.lock();
    let mut statement = conn.prepare(sql).unwrap();
    let columns = statement.column_count();
    let found = statement
        .query_map([], |row| {
            let mut cells = Vec::new();
            for index in 0..columns {
                cells.push(match row.get_ref(index)? {
                    ValueRef::Integer(n) => serde_json::json!(n),
                    ValueRef::Real(n) => serde_json::json!(n),
                    ValueRef::Text(text) => serde_json::json!(String::from_utf8_lossy(text)),
                    _ => serde_json::Value::Null,
                });
            }
            Ok(serde_json::Value::Array(cells))
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    serde_json::Value::Array(found)
}

/// Everything a merge decides, sorted so that two stores can be compared: records' synced
/// fields and profiles, aliases, playtime, achievements and their definitions, sessions with
/// their intervals, save conflicts.
pub(crate) fn state_snapshot(store: &crate::Store) -> serde_json::Value {
    let mut records = Vec::new();
    for row in rows(store, "SELECT id, document FROM game_records ORDER BY id")
        .as_array()
        .unwrap()
    {
        let document: serde_json::Value = serde_json::from_str(row[1].as_str().unwrap()).unwrap();
        // The stored copy of a file is named differently where it came from; the file is not.
        let mut profiles: Vec<serde_json::Value> = document["configProfiles"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|p| {
                let files: Vec<&serde_json::Value> = p["files"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|f| &f["livePath"])
                    .collect();
                serde_json::json!({"id": p["id"], "name": p["name"], "target": p["target"],
                    "files": files})
            })
            .collect();
        profiles.sort_by_key(|p| p["id"].as_str().unwrap_or_default().to_owned());
        records.push(serde_json::json!({
            "id": row[0], "fields": lapis_domain::game_fields(&document), "profiles": profiles,
        }));
    }
    serde_json::json!({
        "records": records,
        "aliases": store.aliases().unwrap(),
        "playtime": rows(store, "SELECT * FROM playtime_totals ORDER BY game_id, device_id"),
        "unlocks": rows(store, "SELECT * FROM achievement_unlocks ORDER BY game_id, api_name, device"),
        "definitions": rows(store, "SELECT * FROM achievements ORDER BY game_id, position"),
        "sessions": rows(store, "SELECT id, game_id, device_id, started_at, ended_at, estimated, app_id
            FROM play_sessions ORDER BY id"),
        "intervals": rows(store, "SELECT * FROM play_intervals ORDER BY session_id, started_at"),
        "conflicts": rows(store, "SELECT id, game_id, heads FROM save_conflicts ORDER BY id"),
    })
}

/// 64 hex digits of `c`: a blob or node name.
pub(crate) fn hex(c: char) -> String {
    c.to_string().repeat(64)
}

/// A game record (id, canonical id, title) created by device `z` as received ops.
pub(crate) fn record_ops(id: uuid::Uuid) -> Vec<serde_json::Value> {
    let entity = id.to_string();
    let set = |wall, field: &str, value| {
        remote_op(
            "z",
            lapis_domain::Hlc::new(wall, 0),
            "game",
            &entity,
            field,
            lapis_domain::OpChange::Set(value),
        )
    };
    vec![
        set(1, "", serde_json::json!({})),
        set(2, "/canonicalId", serde_json::json!("steam:1")),
        set(3, "/title", serde_json::json!("One")),
    ]
}

/// A received `saveNode` op by `device` at `wall` for `game`, and the node's id.
pub(crate) fn node_op(
    device: &str,
    wall: u64,
    game: uuid::Uuid,
    manifest: char,
    parents: &[&str],
) -> (String, serde_json::Value) {
    let parents: Vec<String> = parents.iter().map(|p| (*p).to_owned()).collect();
    let name = lapis_domain::save_node_id(&game, &hex(manifest), &parents);
    let value = serde_json::json!({
        "gameId": game.to_string(), "parents": parents, "manifest": hex(manifest),
        "deviceId": device, "savedAt": format!("2026-01-01T00:00:{:02}Z", wall % 60),
        "sizeBytes": 1, "playtimeSeconds": 0, "reason": null,
    });
    let op = remote_op(
        device,
        lapis_domain::Hlc::new(wall, 0),
        "saveNode",
        &name,
        "",
        lapis_domain::OpChange::Set(value),
    );
    (name, op)
}

/// A received `saveHead` op.
pub(crate) fn head_op(device: &str, wall: u64, game: uuid::Uuid, node: &str) -> serde_json::Value {
    remote_op(
        device,
        lapis_domain::Hlc::new(wall, 0),
        "saveHead",
        &format!("{game}/{device}"),
        "",
        lapis_domain::OpChange::Set(serde_json::json!({"node": node})),
    )
}

/// [`Store::receive_batch`] without the refusal of the datasets that are not synced: the
/// merge of those is deferred 0.6.0 and still tested.
pub(crate) fn receive_unfiltered(
    store: &crate::Store,
    ops: &[serde_json::Value],
) -> crate::MergeReport {
    store
        .write(|tx| {
            for value in ops {
                let op: lapis_domain::SyncOp = serde_json::from_value(value.clone())?;
                if op.check().is_ok() && crate::op_log::insert_op(tx, &op, true, false)?.is_some() {
                    crate::op_clock::observe_in(tx, op.hlc)?;
                }
            }
            crate::merge_apply::apply_in(tx)
        })
        .unwrap()
}
