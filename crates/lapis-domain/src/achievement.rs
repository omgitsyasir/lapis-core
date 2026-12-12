//! Achievements: what a game defines, and how far the player is with each.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::ArtworkImage;

/// One achievement a game has, whoever has unlocked it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AchievementDefinition {
    /// The name the game itself uses, unique in the game and matched exactly.
    pub api_name: String,
    pub name: String,
    pub description: Option<String>,
    /// Not to be shown in full until unlocked.
    pub hidden: bool,
    /// How many players have it, in percent.
    pub global_percent: Option<f32>,
    pub icon: Option<ArtworkImage>,
    /// Shown while it is locked.
    pub icon_locked: Option<ArtworkImage>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AchievementRarity {
    Common,
    Uncommon,
    Rare,
    UltraRare,
}

impl AchievementDefinition {
    /// From `global_percent`; `None` when that isn't known.
    pub fn rarity(&self) -> Option<AchievementRarity> {
        let percent = self.global_percent.filter(|p| p.is_finite())?;
        Some(if percent >= 40.0 {
            AchievementRarity::Common
        } else if percent >= 15.0 {
            AchievementRarity::Uncommon
        } else if percent > 5.0 {
            AchievementRarity::Rare
        } else {
            AchievementRarity::UltraRare
        })
    }

    /// Drops the icons' cached paths, and an icon that is then nowhere.
    pub fn forget_local_icons(&mut self) {
        forget(&mut self.icon);
        forget(&mut self.icon_locked);
    }
}

fn forget(icon: &mut Option<ArtworkImage>) {
    let Some(image) = icon else { return };
    image.local_path = None;
    image.thumb_path = None;
    if image.remote_url.is_none() && image.thumb_url.is_none() && image.stream_url.is_none() {
        *icon = None;
    }
}

/// How far the player is with one achievement.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AchievementProgress {
    pub unlocked_at: Option<DateTime<Utc>>,
    pub current: Option<u32>,
    pub max: Option<u32>,
}

impl AchievementProgress {
    /// Takes in what another device or report knows: the earliest unlock and the highest
    /// counts. The order of merging never matters, nor does merging twice.
    pub fn merge(&mut self, other: &Self) {
        self.unlocked_at = self.unlocked_at.into_iter().chain(other.unlocked_at).min();
        // `None` is smaller than any count.
        self.current = self.current.max(other.current);
        self.max = self.max.max(other.max);
    }
}

/// A definition with the player's progress, as a host shows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Achievement {
    #[serde(flatten)]
    pub definition: AchievementDefinition,
    pub rarity: Option<AchievementRarity>,
    #[serde(flatten)]
    pub progress: AchievementProgress,
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;
    use crate::ArtworkKind;

    #[test]
    fn a_definition_needs_only_its_names() {
        let json = r#"{"apiName":"A","name":"First"}"#;
        let definition: AchievementDefinition = serde_json::from_str(json).unwrap();

        assert_eq!(
            definition,
            AchievementDefinition {
                api_name: "A".into(),
                name: "First".into(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn rarity_follows_the_percentage() {
        use AchievementRarity::{Common, Rare, UltraRare, Uncommon};
        let of = |global_percent| {
            let definition = AchievementDefinition {
                global_percent,
                ..Default::default()
            };
            definition.rarity()
        };
        let cases = [
            (100.0, Common),
            (40.0, Common),
            (39.9, Uncommon),
            (15.0, Uncommon),
            (14.9, Rare),
            (5.1, Rare),
            (5.0, UltraRare),
            (0.0, UltraRare),
        ];
        for (percent, rarity) in cases {
            assert_eq!(of(Some(percent)), Some(rarity), "{percent}");
        }
        assert_eq!(of(None), None);
        assert_eq!(of(Some(f32::NAN)), None);
    }

    #[test]
    fn forgetting_icons_keeps_the_ones_with_an_address() {
        let cached = ArtworkImage {
            local_path: Some("a".into()),
            thumb_path: Some("b".into()),
            ..ArtworkImage::new(ArtworkKind::Icon)
        };
        let mut definition = AchievementDefinition {
            icon: Some(ArtworkImage {
                remote_url: Some("https://example.invalid/a.png".into()),
                ..cached.clone()
            }),
            icon_locked: Some(cached),
            ..Default::default()
        };

        definition.forget_local_icons();

        let icon = definition.icon.unwrap();
        assert_eq!((icon.local_path, icon.thumb_path), (None, None));
        assert!(icon.remote_url.is_some());
        assert_eq!(definition.icon_locked, None);
    }

    #[test]
    fn merging_gives_the_same_result_in_any_order() {
        let progress = |second: Option<u32>, current, max| AchievementProgress {
            unlocked_at: second.map(|s| Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, s).unwrap()),
            current,
            max,
        };
        let merged = |reports: &[AchievementProgress]| {
            let mut total = AchievementProgress::default();
            for report in reports {
                total.merge(report);
            }
            total
        };
        let a = progress(Some(9), Some(3), Some(10));
        let b = progress(Some(2), None, Some(12));
        let c = progress(None, Some(7), None);
        let expected = progress(Some(2), Some(7), Some(12));

        let orders = [
            [a, b, c],
            [a, c, b],
            [b, a, c],
            [b, c, a],
            [c, a, b],
            [c, b, a],
        ];
        for order in orders {
            assert_eq!(merged(&order), expected);
            assert_eq!(merged(&[order, order].concat()), expected);
        }
        assert_eq!(merged(&[merged(&[a, b]), c]), merged(&[a, merged(&[b, c])]));
    }
}
