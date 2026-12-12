use serde::{Deserialize, Serialize};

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtworkImage {
    pub kind: ArtworkKind,
    /// The cached file, shown first. Whether it still exists is the caller's to check.
    pub local_path: Option<String>,
    pub remote_url: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
}

impl ArtworkImage {
    fn has_local(&self) -> bool {
        self.local_path.as_ref().is_some_and(|p| !p.is_empty())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArtworkSet {
    pub images: Vec<ArtworkImage>,
}

impl ArtworkSet {
    /// The best image of a kind: cached ones first, then by sort order.
    pub fn first(&self, kind: ArtworkKind) -> Option<&ArtworkImage> {
        self.images
            .iter()
            .filter(|i| i.kind == kind)
            .min_by_key(|i| (!i.has_local(), i.sort_order))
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
            kind: ArtworkKind::Poster,
            local_path: local.map(str::to_owned),
            remote_url: Some("https://example.invalid/p.jpg".into()),
            sort_order,
        }
    }

    #[test]
    fn prefers_cached_then_sort_order() {
        let set = ArtworkSet {
            images: vec![image(None, 0), image(Some("b"), 2), image(Some("a"), 1)],
        };

        let best = set.first(ArtworkKind::Poster).unwrap();
        assert_eq!(best.local_path.as_deref(), Some("a"));
        assert_eq!(
            set.missing_locally(&[ArtworkKind::Poster, ArtworkKind::Hero]),
            [ArtworkKind::Hero]
        );
    }
}
