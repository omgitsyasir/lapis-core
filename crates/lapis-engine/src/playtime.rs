//! Play history: when games ran, and how long per day. Sessions of every device that syncs
//! with this one are in it; `playtime_days` can be narrowed to one device.

use chrono::{DateTime, Utc};
use lapis_domain::{PlayInterval, PlaytimeDay, playtime_days};
use uuid::Uuid;

use crate::error::LibraryError;
use crate::{LapisEngine, Result};

impl LapisEngine {
    /// The stretches in which a game, or any, ran that overlap `[from, to)`, whole and in the
    /// order they started. Time suspended is in none of them.
    pub async fn play_sessions(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        game: Option<Uuid>,
    ) -> Result<Vec<PlayInterval>> {
        self.blocking(move |inner| Ok(inner.store.play_intervals(from, to, game)?))
            .await
    }

    /// Time played within `[from, to)` per day and game, days turning at midnight
    /// `utc_offset_minutes` from UTC. No time zone is stored: pass the one to show. With
    /// `device_id` only that device's sessions count; `None` counts every device's.
    pub async fn playtime_days(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        utc_offset_minutes: i32,
        device_id: Option<&str>,
    ) -> Result<Vec<PlaytimeDay>> {
        let device_id = device_id.map(str::to_owned);
        self.blocking(move |inner| {
            let mut intervals = inner.store.play_intervals(from, to, None)?;
            if let Some(device) = &device_id {
                intervals.retain(|interval| interval.device_id == *device);
            }
            let days = playtime_days(&intervals, from, to, utc_offset_minutes, Utc::now());
            Ok(days.ok_or(LibraryError::InvalidOffset(utc_offset_minutes))?)
        })
        .await
    }
}
