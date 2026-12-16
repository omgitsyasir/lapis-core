//! Save-path suggestions from PCGamingWiki and the Ludusavi manifest. Suggests only; nothing
//! is written.

use std::path::Path;

use lapis_domain::{CanonicalId, GameEntity, Os, Runtime, SavePathRule};
use lapis_saves::resolve_rules;
use lapis_saves::{ResolveContext, SkipReason, StoreUsers, ludusavi_os, ludusavi_rule, pcgw_rule};
use uuid::Uuid;

use super::manifest_index::IndexEntry;
use super::pcgw_parse::{PcgwEntry, parse_entries, parse_page};
use super::wiki::{CargoQuery, WikiError};
use crate::engine::Inner;
use crate::probe_dto::{
    ManifestSource, MatchedBy, SaveSuggestions, SuggestedKind, SuggestedRule, SuggestionProvider,
    WikiSource,
};
use crate::{LapisEngine, Result};

impl LapisEngine {
    /// What PCGamingWiki and the Ludusavi manifest say about where the game keeps its saves
    /// and configuration, with each path expanded for this device: the wiki's rules first. A
    /// game neither knows gets no source and no rules. Never changes the game's `save_paths`.
    pub async fn suggest_save_paths(&self, game_id: Uuid) -> Result<SaveSuggestions> {
        self.blocking(move |inner| suggest(inner, game_id)).await
    }
}

fn suggest(inner: &Inner, game_id: Uuid) -> Result<SaveSuggestions> {
    let game = super::known_game(inner, game_id)?;
    let context = context_of(inner, &game);
    let mut out = SaveSuggestions::default();
    if let Some((page, matched_by, entries)) =
        wiki_entries(inner, Some(&game.canonical_id), &game.title)?
    {
        out.rules = entries
            .into_iter()
            .map(|e| wiki_rule(&context, e))
            .collect();
        out.source = Some(WikiSource { page, matched_by });
    }
    let (found, _) = inner
        .suggesters
        .manifest
        .find(&game.title, Some(&game.canonical_id));
    if let Some((entry, matched_by)) = found {
        out.rules
            .extend(manifest_rules(&context, &entry, inner.host.os));
        out.manifest = Some(ManifestSource {
            title: entry.title,
            matched_by,
        });
    }
    Ok(out)
}

/// The wiki page of the game and what it lists; `None` when the wiki has no page for it.
pub(super) fn wiki_entries(
    inner: &Inner,
    canonical_id: Option<&CanonicalId>,
    title: &str,
) -> Result<Option<(String, MatchedBy, Vec<PcgwEntry>)>> {
    let Some((page, matched_by)) = find_page(inner, canonical_id, title)? else {
        return Ok(None);
    };
    match inner.suggesters.wiki.page_wikitext(&page) {
        Ok(body) => Ok(Some((page, matched_by, parse_entries(&body)?))),
        Err(WikiError::NotFound(_)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// By Steam AppID when the game has one, otherwise (or when that finds nothing) by title.
fn find_page(
    inner: &Inner,
    canonical_id: Option<&CanonicalId>,
    title: &str,
) -> Result<Option<(String, MatchedBy)>> {
    let wiki = &inner.suggesters.wiki;
    let app_id = canonical_id
        .filter(|id| id.namespace() == "steam")
        .and_then(|id| id.key().parse::<u64>().ok());
    if let Some(app_id) = app_id {
        let body = wiki.cargo_query(&CargoQuery::BySteamAppId(app_id))?;
        if let Some(page) = parse_page(&body)? {
            return Ok(Some((page, MatchedBy::SteamAppId)));
        }
    }
    let body = wiki.cargo_query(&CargoQuery::ByTitle(title.to_owned()))?;
    Ok(parse_page(&body)?.map(|page| (page, MatchedBy::Title)))
}

/// Each manifest path, once per OS it names (this device's when it names none).
pub(super) fn manifest_paths(
    entry: &IndexEntry,
) -> impl Iterator<Item = (SuggestedKind, Option<Os>, &str)> {
    entry.files.iter().flat_map(|file| {
        let kind = if file.config {
            SuggestedKind::Config
        } else {
            SuggestedKind::Save
        };
        let os: Vec<Option<Os>> = if file.os.is_empty() {
            vec![None]
        } else {
            file.os
                .iter()
                .filter_map(|o| ludusavi_os(o))
                .map(Some)
                .collect()
        };
        os.into_iter().map(move |os| (kind, os, file.path.as_str()))
    })
}

fn manifest_rules(context: &ResolveContext, entry: &IndexEntry, host: Os) -> Vec<SuggestedRule> {
    manifest_paths(entry)
        .map(|(kind, os, template)| {
            let rule = ludusavi_rule(template, os, &entry.install_dirs)
                .map_err(|skip| reason(skip).to_owned());
            let os = os.unwrap_or(host);
            let base = base(kind, os, template, SuggestionProvider::Ludusavi);
            checked(context, base, rule)
        })
        .collect()
}

fn context_of(inner: &Inner, game: &GameEntity) -> ResolveContext {
    // Without an install here, `{InstallDir}` points at a folder that is never made.
    let install_dir = game
        .install_dir
        .clone()
        .filter(|_| game.is_installed_here())
        .unwrap_or_else(|| inner.data_dir.join("no-install").join(game.id.to_string()));
    ResolveContext {
        env: inner.host.clone(),
        runtime: Runtime::Native,
        install_dir,
        prefix: None,
        users: StoreUsers::default(),
    }
}

fn exists(path: &Path) -> bool {
    path.try_exists().unwrap_or(false)
}

fn base(
    kind: SuggestedKind,
    os: Os,
    template: &str,
    provider: SuggestionProvider,
) -> SuggestedRule {
    SuggestedRule {
        kind,
        os,
        template: template.to_owned(),
        rule: None,
        resolved_path: None,
        exists: false,
        skipped: None,
        provider,
    }
}

fn wiki_rule(context: &ResolveContext, entry: PcgwEntry) -> SuggestedRule {
    let rule = pcgw_rule(&entry.raw, entry.os).map_err(|skip| skip.to_string());
    let base = base(
        entry.kind,
        entry.os,
        &entry.raw,
        SuggestionProvider::Pcgamingwiki,
    );
    checked(context, base, rule)
}

fn checked(
    context: &ResolveContext,
    mut out: SuggestedRule,
    rule: std::result::Result<SavePathRule, String>,
) -> SuggestedRule {
    let rule = match rule {
        Ok(rule) => rule,
        Err(skip) => {
            out.skipped = Some(skip);
            return out;
        }
    };
    out.rule = Some(rule.clone());
    match resolve_rules(context, std::slice::from_ref(&rule)) {
        Ok(found) => {
            if let Some(location) = found.locations.first() {
                out.exists = exists(&location.path);
                out.resolved_path = Some(location.path.clone());
            } else if let Some(skipped) = found.skipped.first() {
                out.skipped = Some(reason(skipped.reason).to_owned());
            } else {
                out.skipped = Some("other OS".to_owned());
            }
        }
        Err(error) => out.skipped = Some(error.to_string()),
    }
    out
}

fn reason(reason: SkipReason) -> &'static str {
    match reason {
        SkipReason::Registry => "registry",
        SkipReason::Regex => "regex",
        SkipReason::Wildcard => "wildcard",
        SkipReason::UnknownVariable => "unknown variable",
        SkipReason::OtherDrive => "other drive",
        SkipReason::Escapes => "leaves its folder",
        SkipReason::BadPattern => "bad pattern",
        SkipReason::SharedPath => "shared path",
        SkipReason::UnknownStoreUser => "needs the store user id",
    }
}
