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
