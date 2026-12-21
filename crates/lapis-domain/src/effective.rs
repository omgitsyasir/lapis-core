use chrono::{DateTime, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::{
    ArtworkImage, ArtworkKind, CompletionStatus, GameEntity, MediaOverride, Screenshot,
    ScreenshotOverride, Trailer, TrailerOverride,
};

/// What a client shows: the player's override, else the provider's or ledger's value.
/// Derived, never stored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EffectiveDetails {
    pub title: String,
    pub sort_title: String,
    pub released_on: Option<NaiveDate>,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub description: Option<String>,
    pub completion_status: CompletionStatus,
    pub hidden: bool,
    pub favorite: bool,
    pub playtime_seconds: u64,
    pub play_count: u64,
    pub last_played: Option<DateTime<chrono::Utc>>,
    pub icon: Option<ArtworkImage>,
    pub cover: Option<ArtworkImage>,
    pub background: Option<ArtworkImage>,
    pub logo: Option<ArtworkImage>,
    /// Landscape capsule art (library rows/cards).
    pub header: Option<ArtworkImage>,
    pub screenshots: Vec<Screenshot>,
    pub trailers: Vec<Trailer>,
}

impl EffectiveDetails {
    pub fn of(game: &GameEntity) -> Self {
        let user = &game.user;
        let meta = &game.metadata;
        let list = |over: &Option<Vec<String>>, base: &Vec<String>| {
            over.clone().unwrap_or_else(|| base.clone())
        };
        let sort_title = user
            .sort_title
            .clone()
            .or_else(|| {
                meta.sort_title
                    .as_ref()
                    .filter(|s| !s.trim().is_empty())
                    .cloned()
            })
            .unwrap_or_else(|| game.title.clone());
        Self {
            title: game.title.clone(),
            sort_title,
            released_on: user
                .released_on
                .or_else(|| meta.released_on.map(|t| t.date_naive())),
            developers: list(&user.developers, &meta.developers),
            publishers: list(&user.publishers, &meta.publishers),
            genres: list(&user.genres, &meta.genres),
            tags: list(&user.tags, &meta.tags),
            description: user
                .description
                .clone()
                .or_else(|| meta.description.clone()),
            completion_status: user.completion_status,
            hidden: user.hidden,
            favorite: user.favorite,
            playtime_seconds: user
                .playtime_seconds_override
                .unwrap_or_else(|| game.playtime.total_seconds()),
            play_count: user
                .play_count_override
                .unwrap_or_else(|| game.playtime.session_count()),
            last_played: user
                .last_played_override
                .or_else(|| game.playtime.last_played()),
            icon: image(&user.icon, game, ArtworkKind::Icon),
            cover: image(&user.cover, game, ArtworkKind::Poster),
            background: image(&user.background, game, ArtworkKind::Hero),
            logo: logo(&user.logo, game),
            header: image(&user.header, game, ArtworkKind::Header),
            screenshots: screenshots(&user.screenshots, game),
            trailers: trailers(&user.trailers, game),
        }
    }
}

fn image(
    over: &Option<MediaOverride>,
    game: &GameEntity,
    kind: ArtworkKind,
) -> Option<ArtworkImage> {
    match over {
        Some(over) => Some(from_override(over, kind)),
        None => game.artwork.first(kind).cloned(),
    }
}

fn from_override(over: &MediaOverride, kind: ArtworkKind) -> ArtworkImage {
    match over {
        MediaOverride::Local { path, .. } => ArtworkImage {
            local_path: Some(path.clone()),
            ..ArtworkImage::new(kind)
        },
        MediaOverride::Remote { url } => ArtworkImage {
            remote_url: Some(url.clone()),
            ..ArtworkImage::new(kind)
        },
    }
}

fn logo(over: &Option<MediaOverride>, game: &GameEntity) -> Option<ArtworkImage> {
    match over {
        Some(over) => Some(from_override(over, ArtworkKind::Logo)),
        None => game
            .artwork
            .logo
            .clone()
            .or_else(|| game.artwork.first(ArtworkKind::Logo).cloned()),
    }
}

fn screenshots(over: &Option<Vec<ScreenshotOverride>>, game: &GameEntity) -> Vec<Screenshot> {
    let kind = ArtworkKind::Screenshot;
    if let Some(list) = over {
        return list
            .iter()
            .map(|s| Screenshot {
                full: from_override(&s.full, kind),
                thumb: s.thumb.as_ref().map(|t| from_override(t, kind)),
            })
            .collect();
    }
    if !game.artwork.screenshots.is_empty() {
        return game.artwork.screenshots.clone();
    }
    let mut legacy: Vec<_> = game
        .artwork
        .images
        .iter()
        .filter(|i| i.kind == kind)
        .collect();
    legacy.sort_by_key(|i| i.sort_order);
    legacy
        .into_iter()
        .map(|full| Screenshot {
            full: full.clone(),
            thumb: None,
        })
        .collect()
}

fn trailers(over: &Option<Vec<TrailerOverride>>, game: &GameEntity) -> Vec<Trailer> {
    let Some(list) = over else {
        return game.artwork.trailers.clone();
    };
    list.iter()
        .map(|t| Trailer {
            name: t.name.clone(),
            poster: t
                .poster
                .as_ref()
                .map(|p| from_override(p, ArtworkKind::Video)),
            webm: t.webm.clone(),
            mp4: t.mp4.clone(),
            hls: t.hls.clone(),
        })
        .collect()
}

#[cfg(test)]
#[path = "effective_tests.rs"]
mod tests;
