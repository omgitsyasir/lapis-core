//! Rule suggestions for a game or a folder, from every source in a fixed order: hints the
//! game's metadata provider sent, format markers and config files in the folder, the
//! Ludusavi manifest, then PCGamingWiki. A source that can't be reached only adds a warning.

use lapis_domain::{
    CanonicalId, ConfigPathRule, GameEntity, GameProbe, Os, RuleSuggestion, RuleSuggestions,
    SavePathRule,
};
use lapis_fs::{FolderHints, ProbeLimits, probe_folder_hints};
use lapis_saves::{ludusavi_rule, pcgw_rule};
use uuid::Uuid;

use super::manifest_index::IndexEntry;
use super::suggest::{manifest_paths, wiki_entries};
use super::suggest_markers::{achievement_sources, config_paths};
use super::suggest_merge::{Merged, config_rule_of};
use crate::engine::Inner;
use crate::probe_dto::SuggestedKind;
use crate::{LapisEngine, Result};

impl LapisEngine {
    /// Rules worth adding to a game of the library, each `{rule, reason}` with the rule as
    /// its setter takes it: stored provider hints, the install folder's format markers and
    /// config files (when installed here), the Ludusavi manifest and PCGamingWiki. Never
    /// changes the game; a source that can't be reached is named in `warnings`.
    pub async fn suggestions(&self, id: Uuid) -> Result<RuleSuggestions> {
        self.blocking(move |inner| {
            let game = super::known_game(inner, id)?;
            let walked = game
                .install_dir
                .as_deref()
                .filter(|_| game.is_installed_here())
                .and_then(|dir| probe_folder_hints(dir, &game.title, &ProbeLimits::default()).ok());
            let subject = Subject {
                title: &game.title,
                canonical_id: Some(&game.canonical_id),
                game: Some(&game),
                folder: walked.as_ref().map(|(probe, hints)| (probe, hints)),
            };
            Ok(suggest_all(inner, &subject))
        })
        .await
    }
}

/// What the suggestions are for.
#[derive(Debug)]
pub(super) struct Subject<'a> {
    pub title: &'a str,
    pub canonical_id: Option<&'a CanonicalId>,
    /// A game of the library: its stored hints are offered and its rules are not.
    pub game: Option<&'a GameEntity>,
    /// What a walk of the install folder found.
    pub folder: Option<(&'a GameProbe, &'a FolderHints)>,
}

pub(super) fn suggest_all(inner: &Inner, subject: &Subject<'_>) -> RuleSuggestions {
    let mut merged = Merged::new(subject.game);
    if let Some(game) = subject.game {
        merged.saves(game.suggested_save_paths.iter().cloned());
        merged.configs(game.suggested_config_paths.iter().cloned());
    }
    if let Some((probe, hints)) = subject.folder {
        merged.sources(achievement_sources(hints));
        let top_exe = probe.exe_candidates.first().map(|c| c.path.as_str());
        merged.configs(config_paths(hints, top_exe));
    }
    let manifest = &inner.suggesters.manifest;
    let (found, warning) = manifest.find(subject.title, subject.canonical_id);
    if let Some(code) = warning {
        merged.warn(code);
    }
    if let Some((entry, _)) = found {
        let (saves, configs) = from_manifest(&entry);
        merged.saves(saves);
        merged.configs(configs);
    }
    match wiki_entries(inner, subject.canonical_id, subject.title) {
        Ok(Some((page, _, entries))) => {
            let reason = format!("PCGamingWiki: {page}");
            let translated = entries.iter().filter_map(|e| {
                let rule = pcgw_rule(&e.raw, e.os).ok()?;
                Some((e.kind, rule))
            });
            let (saves, configs) = split(translated, &reason);
            merged.saves(saves);
            merged.configs(configs);
        }
        Ok(None) => {}
        Err(error) => merged.warn(error.code),
    }
    merged.finish()
}

/// The manifest's rules; paths that differ only by OS become one rule naming each.
fn from_manifest(
    entry: &IndexEntry,
) -> (
    Vec<RuleSuggestion<SavePathRule>>,
    Vec<RuleSuggestion<ConfigPathRule>>,
) {
    let mut rules: Vec<(SuggestedKind, SavePathRule)> = Vec::new();
    for (kind, os, template) in manifest_paths(entry) {
        let Ok(rule) = ludusavi_rule(template, os, &entry.install_dirs) else {
            continue;
        };
        let same = rules
            .iter_mut()
            .find(|(k, r)| *k == kind && r.path == rule.path && r.include == rule.include);
        match same {
            Some((_, held)) if !held.os.is_empty() && !rule.os.is_empty() => {
                let os: Vec<Os> = rule
                    .os
                    .into_iter()
                    .filter(|o| !held.os.contains(o))
                    .collect();
                held.os.extend(os);
            }
            Some(_) => {}
            None => rules.push((kind, rule)),
        }
    }
    split(rules, &format!("Ludusavi manifest: {}", entry.title))
}

/// Save rules as they are, config ones as config path rules.
fn split(
    rules: impl IntoIterator<Item = (SuggestedKind, SavePathRule)>,
    reason: &str,
) -> (
    Vec<RuleSuggestion<SavePathRule>>,
    Vec<RuleSuggestion<ConfigPathRule>>,
) {
    let (mut saves, mut configs) = (Vec::new(), Vec::new());
    for (kind, rule) in rules {
        match kind {
            SuggestedKind::Save => saves.push(RuleSuggestion::new(rule, reason)),
            SuggestedKind::Config => {
                configs.extend(config_rule_of(&rule).map(|r| RuleSuggestion::new(r, reason)));
            }
        }
    }
    (saves, configs)
}
