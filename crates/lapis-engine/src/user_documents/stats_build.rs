//! The stats document as this device computes it (`protocol/v1/lapis-identity.md` §11): from
//! the library and the playtime of every device, naming a game by its canonical id only.
//! Since 0.1.0-beta.11.

use std::collections::BTreeMap;

use lapis_domain::{
    AchievementCounts, GameEntity, Hlc, KIND_STATS, MAX_STATS_GAMES, MAX_STATS_ID_BYTES,
    MAX_STATS_RARE, MAX_STATS_RARE_NAME_BYTES, MAX_STATS_RECENT, RareUnlock, StatsGame,
    StatsPayload, check_payload_size,
};
use lapis_store::Store;

use super::codes::DocumentError;
use super::sink::{Audience, Outbound};
use crate::engine::Inner;
use crate::user_identity::IdentityError;
use crate::user_identity::api::require_ready;

/// The share of players below which an unlocked achievement is called rare.
const RARE_BELOW_PERCENT: f32 = 15.0;
/// The longest game name of a document, in bytes.
pub(crate) const GAME_NAME_BYTES: usize = 96;

/// `text` cut to at most `limit` bytes at a character boundary.
pub(crate) fn clip_bytes(text: &str, limit: usize) -> String {
    let mut end = text.len().min(limit);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// The achievements of a game as a document counts them, and its rare unlocks.
fn achievement_summary(
    store: &Store,
    game: &GameEntity,
) -> Result<(Option<AchievementCounts>, Vec<RareUnlock>), DocumentError> {
    let list = store.achievements(game.id)?;
    if list.is_empty() {
        return Ok((None, Vec::new()));
    }
    let unlocked = list.iter().filter(|a| a.progress.unlocked_at.is_some());
    let mut rare: Vec<RareUnlock> = unlocked
        .clone()
        .filter_map(|a| {
            let percent = a.definition.global_percent.filter(|p| p.is_finite())?;
            let named = !a.definition.api_name.is_empty()
                && a.definition.api_name.len() <= MAX_STATS_ID_BYTES;
            (named && (0.0..RARE_BELOW_PERCENT).contains(&percent)).then(|| RareUnlock {
                id: a.definition.api_name.clone(),
                name: clip_bytes(&a.definition.name, MAX_STATS_RARE_NAME_BYTES),
                percent: f64::from(percent),
            })
        })
        .collect();
    rare.sort_by(|a, b| {
        a.percent
            .total_cmp(&b.percent)
            .then_with(|| a.id.cmp(&b.id))
    });
    rare.truncate(MAX_STATS_RARE);
    let counts = AchievementCounts {
        unlocked: u32::try_from(unlocked.count()).unwrap_or(u32::MAX),
        total: u32::try_from(list.len()).unwrap_or(u32::MAX),
    };
    Ok((Some(counts), rare))
}

/// One entry per canonical id, from the games that were played and are not hidden.
fn played_games(store: &Store) -> Result<(u64, Vec<StatsGame>), DocumentError> {
    let mut total = 0u64;
    let mut by_id: BTreeMap<String, StatsGame> = BTreeMap::new();
    for game in store.games()? {
        let seconds = game.playtime.total_seconds();
        if game.user.hidden || seconds == 0 {
            continue;
        }
        total = total.saturating_add(seconds);
        let last = game.playtime.last_played().map(|at| at.timestamp_millis());
        let canonical = game.canonical_id.to_string();
        if let Some(held) = by_id.get_mut(&canonical) {
            held.seconds = held.seconds.saturating_add(seconds);
            held.last_played_ms = held.last_played_ms.max(last);
            continue;
        }
        let (achievements, rare) = achievement_summary(store, &game)?;
        by_id.insert(
            canonical.clone(),
            StatsGame {
                canonical_id: canonical,
                name: clip_bytes(&game.title, GAME_NAME_BYTES),
                seconds,
                last_played_ms: last,
                achievements,
                rare,
            },
        );
    }
    Ok((total, by_id.into_values().collect()))
}

/// The stats at `version`, issued at `now_ms`: the most played 200 games, trimmed until the
/// payload fits. `totalSeconds` counts every game, the dropped ones too.
pub(crate) fn compute_stats(
    inner: &Inner,
    version: Hlc,
    now_ms: i64,
) -> Result<StatsPayload, DocumentError> {
    let (total, games) = played_games(&inner.store)?;
    let mut stats = StatsPayload::empty(version, now_ms);
    stats.total_seconds = total;
    stats.games = games;
    stats.sort_games();
    stats.games.truncate(MAX_STATS_GAMES);
    stats.trim_to_budget()?;
    let mut recent: Vec<&StatsGame> = stats
        .games
        .iter()
        .filter(|g| g.last_played_ms.is_some())
        .collect();
    recent.sort_by(|a, b| {
        b.last_played_ms
            .cmp(&a.last_played_ms)
            .then_with(|| a.canonical_id.cmp(&b.canonical_id))
    });
    stats.recent = recent
        .into_iter()
        .take(MAX_STATS_RECENT)
        .map(|g| g.canonical_id.clone())
        .collect();
    stats.check()?;
    Ok(stats)
}

/// The stats now, for `my_documents` before anything was published: a version made from the
/// clock's wall time, so that reading never moves the store's clock.
pub(crate) fn current_stats(inner: &Inner) -> Result<StatsPayload, DocumentError> {
    let now = inner.documents.now_ms();
    let wall = u64::try_from(now).unwrap_or(0);
    compute_stats(inner, Hlc::new(wall, 0), now)
}

/// Builds, signs, keeps and sends the stats. Nothing happens on a device that is not ready.
/// True when a document was published.
pub(crate) fn publish_stats(inner: &Inner) -> Result<bool, DocumentError> {
    let view = match require_ready(inner) {
        Ok(view) => view,
        Err(IdentityError::None | IdentityError::Revoked) => return Ok(false),
        Err(other) => return Err(other.into()),
    };
    let key = view
        .ready_key(&inner.device_id)
        .ok_or(IdentityError::None)?;
    let now = inner.documents.now_ms();
    let stats = compute_stats(inner, inner.store.next_version()?, now)?;
    let bytes = stats.to_payload()?;
    check_payload_size(bytes.len())?;
    let envelope = key.sign_envelope(KIND_STATS, &bytes)?;
    let out = Outbound::from_envelope(Audience::Friends, &envelope, None)?;
    inner.documents.set_stats(stats, envelope);
    inner.documents.send(out);
    Ok(true)
}

#[cfg(test)]
#[path = "stats_build_tests.rs"]
mod tests;
