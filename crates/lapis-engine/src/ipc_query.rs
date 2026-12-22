//! What a run may ask about itself: `sessionInfo` and `achievementSummary`.

use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use lapis_domain::{Achievement, ArtworkImage, EffectiveDetails};
use lapis_rpc::types::{
    AchievementSummaryResult, InProgressAchievement, MAX_IN_PROGRESS, MAX_RECENT,
    RecentAchievement, SessionInfoResult,
};
use lapis_rpc::{Refusal, Reply};
use uuid::Uuid;

use crate::engine::Inner;
use crate::ipc_achievement::{MAX_NAME_BYTES, clipped, describe};
use crate::run_attributes::live_run;
use crate::{LapisEngine, Result};

fn text(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::AutoSi, true)
}

/// The game's open play session; without one the run is over.
pub(crate) async fn session_info(engine: &LapisEngine, game_id: Uuid) -> Result<Reply, Refusal> {
    let found = engine.blocking(move |inner| session_of(inner, game_id, Utc::now()));
    let found = found.await.map_err(|error| Refusal::new(error.code))?;
    found.map(Reply::SessionInfo).ok_or(Refusal::RUN_OVER)
}

fn session_of(
    inner: &Inner,
    game_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<SessionInfoResult>> {
    let Some(game) = inner.store.game(game_id)? else {
        return Ok(None);
    };
    let open = inner.store.list_open_sessions()?;
    let Some(session) = open.into_iter().rfind(|s| s.game_id == game_id) else {
        return Ok(None);
    };
    // Counted as `end_session` would if it ended now: the intervals added up, then cut to
    // whole seconds, time suspended left out.
    let margin = TimeDelta::seconds(1);
    let from = session.started_at - margin;
    let intervals = inner
        .store
        .play_intervals(from, now + margin, Some(game_id))?;
    let played = intervals
        .iter()
        .filter(|interval| interval.session_id == session.id)
        .map(|interval| {
            let ended = interval.ended_at.unwrap_or(now);
            (ended - interval.started_at).max(TimeDelta::zero())
        })
        .fold(TimeDelta::zero(), |sum, interval| sum + interval);
    let played = u64::try_from(played.num_seconds()).unwrap_or(0);
    let effective = EffectiveDetails::of(&game);
    let title = effective.title;
    let game_icon_path = icon_path(inner, effective.icon.as_ref());
    let attributes = live_run(inner, game_id).map(|run| run.attributes);
    let attributes = attributes.unwrap_or_default();
    Ok(Some(SessionInfoResult {
        started_at: text(session.started_at),
        playtime_seconds: played,
        total_playtime_seconds: game.playtime.total_seconds().saturating_add(played),
        game_name: Some(title).filter(|title| !title.is_empty()),
        game_icon_path,
        // Always sent (`{}` when there are none): a client reads its absence as an older engine.
        attributes: Some(attributes),
    }))
}

/// The game's cached icon as an absolute local file path, when one exists. User icon overrides
/// are absolute paths already; cached provider icons are relative to the media root.
fn icon_path(inner: &Inner, icon: Option<&ArtworkImage>) -> Option<String> {
    let local = icon?
        .local_path
        .as_deref()
        .filter(|path| !path.trim().is_empty())?;
    let path = inner.media_root().join(local);
    path.is_file()
        .then(|| path.to_string_lossy().into_owned())
        .filter(|path| !path.is_empty())
}

/// Counts, the latest unlocks and what is under way, from the stored achievements.
pub(crate) async fn achievement_summary(
    engine: &LapisEngine,
    game_id: Uuid,
) -> Result<Reply, Refusal> {
    let summary = engine.blocking(move |inner| {
        let achievements = inner.store.achievements(game_id)?;
        Ok(summarize(achievements, inner))
    });
    let summary = summary.await.map_err(|error| Refusal::new(error.code))?;
    Ok(Reply::AchievementSummary(summary))
}

fn summarize(achievements: Vec<Achievement>, inner: &Inner) -> AchievementSummaryResult {
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let total = count(achievements.len());
    let (mut unlocked, mut locked): (Vec<_>, Vec<_>) = achievements
        .into_iter()
        .partition(|a| a.progress.unlocked_at.is_some());
    unlocked.sort_by(|a, b| {
        let newest = b.progress.unlocked_at.cmp(&a.progress.unlocked_at);
        newest.then_with(|| a.definition.api_name.cmp(&b.definition.api_name))
    });
    let media_root = inner.media_root();
    let recent = unlocked.iter().take(MAX_RECENT).filter_map(|achievement| {
        let details = describe(&achievement.definition, &media_root);
        Some(RecentAchievement {
            api_name: achievement.definition.api_name.clone(),
            name: details.name,
            unlocked_at: text(achievement.progress.unlocked_at?),
            rarity: details.rarity,
            icon_path: details.icon_path,
        })
    });
    let recent = recent.collect();
    locked.sort_by(|a, b| a.definition.api_name.cmp(&b.definition.api_name));
    let in_progress = locked.into_iter().filter_map(|achievement| {
        let (current, max) = (achievement.progress.current?, achievement.progress.max?);
        let name = clipped(&achievement.definition.name, MAX_NAME_BYTES);
        (max > 0).then_some(InProgressAchievement {
            api_name: achievement.definition.api_name,
            name,
            current,
            max,
        })
    });
    AchievementSummaryResult {
        unlocked: count(unlocked.len()),
        total,
        recent,
        in_progress: in_progress.take(MAX_IN_PROGRESS).collect(),
    }
}

#[cfg(test)]
#[path = "ipc_query_tests.rs"]
mod tests;
