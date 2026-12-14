use serde::{Deserialize, Serialize};

use crate::artwork_media::{Screenshot, Trailer};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ArtworkKind {
    /// 2:3 cover.
    Poster,
    /// Wide background behind the page header.
    Hero,
    /// Transparent title logo.
    Logo,
    /// Landscape store capsule.
    Header,
    Icon,
    Screenshot,
    Video,
    Other,
}

/// How a video stream is packaged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StreamKind {
    Hls,
    Dash,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtworkImage {
    pub kind: ArtworkKind,
    /// The cached file, shown first. `/`-separated and relative to the engine's media root.
    /// Whether it still exists is the caller's to check.
    pub local_path: Option<String>,
    pub remote_url: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default)]
    pub title: Option<String>,
    /// The cached thumbnail, relative to the media root like `local_path`.
    #[serde(default)]
    pub thumb_path: Option<String>,
    #[serde(default)]
    pub thumb_url: Option<String>,
    #[serde(default)]
    pub stream_url: Option<String>,
    #[serde(default)]
    pub stream_kind: Option<StreamKind>,
}

impl ArtworkImage {
    /// An image of `kind` with nothing filled in.
    pub fn new(kind: ArtworkKind) -> Self {
        Self {
            kind,
            local_path: None,
            remote_url: None,
            sort_order: 0,
            title: None,
            thumb_path: None,
            thumb_url: None,
            stream_url: None,
            stream_kind: None,
        }
    }

    fn has_local(&self) -> bool {
        self.local_path.as_ref().is_some_and(|p| !p.is_empty())
    }
}

/// Where the logo sits over the hero image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LogoPin {
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    Center,
    CenterRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogoPosition {
    pub pin: LogoPin,
    /// Of the hero's width, in percent.
    pub width_pct: f32,
    /// Of the hero's height, in percent.
    pub height_pct: f32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArtworkSet {
    pub images: Vec<ArtworkImage>,
    pub logo_position: Option<LogoPosition>,
    pub logo: Option<ArtworkImage>,
    pub screenshots: Vec<Screenshot>,
    pub trailers: Vec<Trailer>,
}

impl ArtworkSet {
    /// The best image of a kind: cached ones first, then by sort order.
    pub fn first(&self, kind: ArtworkKind) -> Option<&ArtworkImage> {
        self.images
            .iter()
            .filter(|i| i.kind == kind)
            .min_by_key(|i| (!i.has_local(), i.sort_order))
    }

    /// Every non-empty cached file the set names: images, logo, screenshots (full and
    /// thumbnail) and trailer posters. Pruning must keep all of them.
    pub fn media_paths(&self) -> impl Iterator<Item = &str> {
        let singles = self.images.iter().chain(self.logo.iter());
        let shots = self
            .screenshots
            .iter()
            .flat_map(|s| std::iter::once(&s.full).chain(s.thumb.iter()));
        let posters = self.trailers.iter().filter_map(|t| t.poster.as_ref());
        singles.chain(shots).chain(posters).flat_map(|i| {
            [i.local_path.as_deref(), i.thumb_path.as_deref()]
                .into_iter()
                .flatten()
                .filter(|p| !p.is_empty())
        })
    }

    /// Which of `kinds` have no local file recorded.
    pub fn missing_locally(&self, kinds: &[ArtworkKind]) -> Vec<ArtworkKind> {
        kinds
            .iter()
            .copied()
            .filter(|&k| !self.images.iter().any(|i| i.kind == k && i.has_local()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(local: Option<&str>, sort_order: i32) -> ArtworkImage {
        ArtworkImage {
            local_path: local.map(str::to_owned),
            remote_url: Some("https://example.invalid/p.jpg".into()),
            sort_order,
            ..ArtworkImage::new(ArtworkKind::Poster)
        }
    }

    #[test]
    fn prefers_cached_then_sort_order() {
        let set = ArtworkSet {
            images: vec![image(None, 0), image(Some("b"), 2), image(Some("a"), 1)],
            ..ArtworkSet::default()
        };

        let best = set.first(ArtworkKind::Poster).unwrap();
        assert_eq!(best.local_path.as_deref(), Some("a"));
        assert_eq!(
            set.missing_locally(&[ArtworkKind::Poster, ArtworkKind::Hero]),
            [ArtworkKind::Hero]
        );
    }

    #[test]
    fn documents_without_the_newer_fields_load() {
        let old = r#"{"images":[{"kind":"Poster","localPath":"p.jpg","remoteUrl":null}]}"#;
        let set: ArtworkSet = serde_json::from_str(old).unwrap();

        assert_eq!(set.logo_position, None);
        assert_eq!(
            set.images,
            [ArtworkImage {
                local_path: Some("p.jpg".into()),
                ..ArtworkImage::new(ArtworkKind::Poster)
            }]
        );
    }
}
