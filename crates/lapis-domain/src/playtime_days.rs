//! Play history by calendar day.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, NaiveTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MINUTES_PER_DAY: u32 = 24 * 60;

/// A stretch of a session in which the game ran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayInterval {
    pub session_id: Uuid,
    pub game_id: Uuid,
    pub device_id: String,
    pub started_at: DateTime<Utc>,
    /// `None` while the game runs.
    pub ended_at: Option<DateTime<Utc>>,
    /// Of a session whose end nobody saw.
    #[serde(default)]
    pub estimated: bool,
}

/// What one game was played on one day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaytimeDay {
    pub date: NaiveDate,
    pub game_id: Uuid,
    pub seconds: u64,
}

/// The time of `intervals` within `[from, to)` per day and game, ordered by both. Days turn
/// at midnight `utc_offset_minutes` from UTC, and an open interval ends at `now`. `None` for
/// an offset of a day or more.
pub fn playtime_days(
    intervals: &[PlayInterval],
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    utc_offset_minutes: i32,
    now: DateTime<Utc>,
) -> Option<Vec<PlaytimeDay>> {
    if utc_offset_minutes.unsigned_abs() >= MINUTES_PER_DAY {
        return None;
    }
    let offset = TimeDelta::minutes(utc_offset_minutes.into());
    let mut days: BTreeMap<(NaiveDate, Uuid), TimeDelta> = BTreeMap::new();
    for interval in intervals {
        let end = interval.ended_at.unwrap_or(now).min(to);
        let mut cursor = interval.started_at.max(from);
        while cursor < end {
            let Some(local) = cursor.naive_utc().checked_add_signed(offset) else {
                break;
            };
            let date = local.date();
            let midnight = date
                .succ_opt()
                .and_then(|d| d.and_time(NaiveTime::MIN).checked_sub_signed(offset));
            let next = midnight.map_or(end, |m| m.and_utc().min(end));
            *days.entry((date, interval.game_id)).or_default() += next - cursor;
            cursor = next;
        }
    }
    Some(
        days.into_iter()
            .filter_map(|((date, game_id), played)| {
                let seconds = u64::try_from(played.num_seconds()).ok()?;
                (seconds > 0).then_some(PlaytimeDay {
                    date,
                    game_id,
                    seconds,
                })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn at(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, day, hour, minute, 0).unwrap()
    }

    fn interval(start: DateTime<Utc>, end: Option<DateTime<Utc>>) -> PlayInterval {
        PlayInterval {
            session_id: Uuid::nil(),
            game_id: Uuid::nil(),
            device_id: "pc".to_owned(),
            started_at: start,
            ended_at: end,
            estimated: false,
        }
    }

    /// (day of January, seconds) over the whole month.
    fn days(intervals: &[PlayInterval], offset: i32) -> Vec<(u32, u64)> {
        let found = playtime_days(intervals, at(1, 0, 0), at(31, 0, 0), offset, at(20, 0, 0));
        let day = |d: NaiveDate| chrono::Datelike::day(&d);
        let found = found.unwrap().into_iter();
        found.map(|d| (day(d.date), d.seconds)).collect()
    }

    #[test]
    fn an_interval_splits_at_local_midnight() {
        // 23:00 to 01:00 local, at each offset.
        for (offset, start) in [
            (0, at(10, 23, 0)),
            (330, at(10, 17, 30)),
            (-480, at(11, 7, 0)),
        ] {
            let played = [interval(start, Some(start + TimeDelta::hours(2)))];
            assert_eq!(days(&played, offset), [(10, 3600), (11, 3600)], "{offset}");
        }
    }

    #[test]
    fn long_and_open_intervals_and_the_range() {
        let long = [interval(at(2, 12, 0), Some(at(4, 6, 0)))];
        assert_eq!(days(&long, 0), [(2, 43200), (3, 86400), (4, 21600)]);
        let open = [interval(at(19, 23, 0), None)];
        assert_eq!(days(&open, 0), [(19, 3600)]);

        let clipped = playtime_days(&long, at(3, 6, 0), at(3, 7, 0), 0, at(20, 0, 0)).unwrap();
        assert_eq!(clipped.len(), 1);
        assert_eq!(clipped[0].seconds, 3600);
        let empty = playtime_days(&long, at(4, 0, 0), at(3, 0, 0), 0, at(20, 0, 0));
        assert!(empty.unwrap().is_empty());
    }

    #[test]
    fn parts_add_up_before_they_are_cut_to_seconds() {
        let start = at(1, 1, 0);
        let part = |i: i64| {
            let from = start + TimeDelta::seconds(i * 10);
            interval(from, Some(from + TimeDelta::milliseconds(600)))
        };
        assert_eq!(days(&[part(0), part(1)], 0), [(1, 1)]);
        assert!(days(&[part(0)], 0).is_empty());
    }

    #[test]
    fn an_offset_of_a_day_is_refused() {
        for offset in [1440, -1440, i32::MIN] {
            assert!(playtime_days(&[], at(1, 0, 0), at(2, 0, 0), offset, at(2, 0, 0)).is_none());
        }
        assert!(playtime_days(&[], at(1, 0, 0), at(2, 0, 0), 1439, at(2, 0, 0)).is_some());
    }
}
