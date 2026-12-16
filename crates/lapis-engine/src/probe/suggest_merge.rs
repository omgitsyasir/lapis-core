//! Puts suggestions from every source together: each held to its setter's checks, none the
//! game already has, no duplicates (the first reason stays), at most 32 a list.

use lapis_domain::{
    AchievementSource, ConfigPathRule, GameEntity, RuleSuggestion, RuleSuggestions, SavePathRule,
};

use crate::achievement_rules::check_achievement_sources;
use crate::config_rules::check_config_paths;
use crate::editing::check_new_save_paths;

/// The most suggestions of one kind.
pub(crate) const MAX_SUGGESTIONS: usize = 32;

/// Collects suggestions in source order.
#[derive(Debug, Default)]
pub(super) struct Merged {
    out: RuleSuggestions,
    existing_saves: Vec<SavePathRule>,
    existing_sources: Vec<AchievementSource>,
    existing_configs: Vec<ConfigPathRule>,
}

impl Merged {
    /// What `game` already holds is never suggested.
    pub(super) fn new(game: Option<&GameEntity>) -> Self {
        let mut merged = Self::default();
        if let Some(game) = game {
            merged.existing_saves = game.save_paths.clone();
            merged.existing_sources = game.achievement_sources.clone();
            merged.existing_configs = game.config_paths.clone();
        }
        merged
    }

    pub(super) fn saves(&mut self, items: impl IntoIterator<Item = RuleSuggestion<SavePathRule>>) {
        for item in items {
            let rule = &item.rule;
            let same = |r: &SavePathRule| r.path == rule.path && r.include == rule.include;
            let fits = check_new_save_paths(std::slice::from_ref(rule)).is_ok();
            let list = &mut self.out.save_paths;
            if fits
                && !self.existing_saves.iter().any(same)
                && !list.iter().any(|s| same(&s.rule))
                && list.len() < MAX_SUGGESTIONS
            {
                list.push(item);
            }
        }
    }

    pub(super) fn sources(
        &mut self,
        items: impl IntoIterator<Item = RuleSuggestion<AchievementSource>>,
    ) {
        for item in items {
            let rule = &item.rule;
            let fits = check_achievement_sources(std::slice::from_ref(rule)).is_ok();
            let list = &mut self.out.achievement_sources;
            if fits
                && !self.existing_sources.contains(rule)
                && !list.iter().any(|s| s.rule == *rule)
                && list.len() < MAX_SUGGESTIONS
            {
                list.push(item);
            }
        }
    }

    pub(super) fn configs(
        &mut self,
        items: impl IntoIterator<Item = RuleSuggestion<ConfigPathRule>>,
    ) {
        for item in items {
            let path = item.rule.path.as_str();
            let fits = check_config_paths(std::slice::from_ref(&item.rule)).is_ok();
            let list = &mut self.out.config_paths;
            if fits
                && !self.existing_configs.iter().any(|r| r.path == path)
                && !list.iter().any(|s| s.rule.path == path)
                && list.len() < MAX_SUGGESTIONS
            {
                list.push(item);
            }
        }
    }

    pub(super) fn warn(&mut self, code: &str) {
        if !self.out.warnings.iter().any(|w| w == code) {
            self.out.warnings.push(code.to_owned());
        }
    }

    pub(super) fn finish(self) -> RuleSuggestions {
        self.out
    }
}

/// The config rule for a translated save-style path: the file itself when its last segment
/// names a file (has a `.` or a wildcard), else every file of the folder. `None` for a path
/// with a store variable, which config rules can't hold.
pub(super) fn config_rule_of(rule: &SavePathRule) -> Option<ConfigPathRule> {
    if rule.path.contains("{Store") {
        return None;
    }
    let path = match rule.include.first() {
        Some(pattern) => format!("{}/{pattern}", rule.path),
        None => {
            let last = rule.path.rsplit('/').next().unwrap_or_default();
            if last.contains(['.', '*', '?']) {
                rule.path.clone()
            } else {
                format!("{}/*", rule.path)
            }
        }
    };
    Some(ConfigPathRule {
        path,
        snapshot: false,
    })
}
