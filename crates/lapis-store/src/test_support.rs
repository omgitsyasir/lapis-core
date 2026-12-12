use chrono::{DateTime, TimeZone, Utc};
use lapis_domain::{CanonicalId, GameEntity};

pub(crate) fn at(second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, second).unwrap()
}

/// A new entity (fresh id) for Steam app `app_id`.
pub(crate) fn game(app_id: u64) -> GameEntity {
    GameEntity::new(CanonicalId::steam(app_id), format!("Game {app_id}"))
}
