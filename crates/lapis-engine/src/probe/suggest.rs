//! Save-path suggestions from PCGamingWiki. Suggests only; nothing is written.

use std::path::Path;

use lapis_domain::{GameEntity, Runtime};
use lapis_saves::{ResolveContext, SkipReason, StoreUsers, pcgw_rule, resolve_rules};
use uuid::Uuid;

use super::pcgw_parse::{PcgwEntry, parse_entries, parse_page};
use super::wiki::{CargoQuery, WikiError};
use crate::engine::Inner;
use crate::probe_dto::{MatchedBy, SaveSuggestions, SuggestedRule, WikiSource};
use crate::{LapisEngine, Result};

impl LapisEngine {
    /// What PCGamingWiki says about where the game keeps its saves and configuration, with
    /// each path expanded for this device. A game the wiki doesn't know gets no source and
    /// no rules. Never changes the game's `save_paths`.
    pub async fn suggest_save_paths(&self, game_id: Uuid) -> Result<SaveSuggestions> {
        self.blocking(move |inner| suggest(inner, game_id)).await
    }
}

fn suggest(inner: &Inner, game_id: Uuid) -> Result<SaveSuggestions> {
    let game = super::known_game(inner, game_id)?;
    let Some((page, matched_by)) = find_page(inner, &game)? else {
        return Ok(SaveSuggestions::default());
    };
    let entries = match inner.wiki.page_wikitext(&page) {
        Ok(body) => parse_entries(&body)?,
        Err(WikiError::NotFound(_)) => return Ok(SaveSuggestions::default()),
        Err(error) => return Err(error.into()),
    };
    let context = context_of(inner, &game);
    Ok(SaveSuggestions {
        source: Some(WikiSource { page, matched_by }),
        rules: entries
            .into_iter()
            .map(|e| suggested(&context, e))
            .collect(),
    })
}

/// By Steam AppID when the game has one, otherwise (or when that finds nothing) by title.
fn find_page(inner: &Inner, game: &GameEntity) -> Result<Option<(String, MatchedBy)>> {
    let app_id = Some(&game.canonical_id)
        .filter(|id| id.namespace() == "steam")
        .and_then(|id| id.key().parse::<u64>().ok());
    if let Some(app_id) = app_id {
        let body = inner.wiki.cargo_query(&CargoQuery::BySteamAppId(app_id))?;
        if let Some(page) = parse_page(&body)? {
            return Ok(Some((page, MatchedBy::SteamAppId)));
        }
    }
    let body = inner
        .wiki
        .cargo_query(&CargoQuery::ByTitle(game.title.clone()))?;
    Ok(parse_page(&body)?.map(|page| (page, MatchedBy::Title)))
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

fn suggested(context: &ResolveContext, entry: PcgwEntry) -> SuggestedRule {
    let mut out = SuggestedRule {
        kind: entry.kind,
        os: entry.os,
        template: entry.raw.clone(),
        rule: None,
        resolved_path: None,
        exists: false,
        skipped: None,
    };
    let rule = match pcgw_rule(&entry.raw, entry.os) {
        Ok(rule) => rule,
        Err(skip) => {
            out.skipped = Some(skip.to_string());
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
