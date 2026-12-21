//! How a provider's description goes into what a game already has. By default the game's value
//! wins and the provider fills gaps; with `replace` the provider's wins. Provider artwork is
//! refreshed either way (the player's artwork overrides live in `UserDetails`). Either way, what
//! the provider leaves out blanks nothing, and nothing already listed is removed.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use lapis_domain::{
    AchievementDefinition, ArtworkImage, ArtworkSet, DlcEntry, GameEntity, GameMetadata,
    LaunchAction, SavePathRule, Screenshot, Trailer,
};

use crate::editing::follow_actions;

/// The game's metadata after `incoming` from the extension `provider`.
pub(crate) fn metadata(
    old: &GameMetadata,
    mut incoming: GameMetadata,
    provider: &str,
    now: DateTime<Utc>,
    replace: bool,
) -> GameMetadata {
    // These are the player's own.
    incoming.notes = None;
    incoming.collections = Vec::new();
    let protection = old.protection.merge(&incoming.protection);
    let mut merged = if replace {
        incoming.fill_from(old);
        incoming
    } else {
        let mut kept = old.clone();
        kept.fill_from(&incoming);
        kept
    };
    merged.protection = protection;
    merged.source = Some(provider.to_owned());
    merged.fetched_on = Some(now);
    merged
}

/// Swaps every image of a kind the provider sent for the provider's; kinds it did not send
/// stay. Artwork is provider data (the player's overrides live in `UserDetails`), so a plain
/// refresh updates it too instead of keeping an outdated image forever.
pub(crate) fn artwork(old: &ArtworkSet, incoming: Vec<ArtworkImage>) -> ArtworkSet {
    let mut set = old.clone();
    set.images
        .retain(|i| !incoming.iter().any(|new| new.kind == i.kind));
    set.images.extend(incoming);
    set
}

/// Merges the provider's logo, screenshots and trailers: by default only into gaps, with
/// `replace` whatever the provider sent wins. What it left out never blanks anything.
pub(crate) fn rich_media(
    set: &mut ArtworkSet,
    (logo, screenshots, trailers): (Option<ArtworkImage>, Vec<Screenshot>, Vec<Trailer>),
    replace: bool,
) {
    take(&mut set.logo, logo, replace);
    if !screenshots.is_empty() && (replace || set.screenshots.is_empty()) {
        set.screenshots = screenshots;
    }
    if !trailers.is_empty() && (replace || set.trailers.is_empty()) {
        set.trailers = trailers;
    }
}

/// Takes `new` when there is one and the game has none, or is to be replaced.
fn take<T>(mine: &mut Option<T>, new: Option<T>, replace: bool) {
    if new.is_some() && (replace || mine.is_none()) {
        *mine = new;
    }
}

/// [`take`], where blank text counts as none.
fn take_text(mine: &mut Option<String>, new: Option<String>, replace: bool) {
    let given = |text: &String| !text.trim().is_empty();
    let has = mine.as_ref().is_some_and(given);
    if new.as_ref().is_some_and(given) && (replace || !has) {
        *mine = new;
    }
}

/// Entries are matched by canonical id, else by name. New ones are neither owned nor
/// installed, and what the game says of that never changes.
pub(crate) fn dlc(old: &[DlcEntry], incoming: Vec<DlcEntry>, replace: bool) -> Vec<DlcEntry> {
    let mut merged = old.to_vec();
    let mut matched = HashSet::new();
    // Every id is matched first, or a name could take the entry another one's id names.
    let by_id: Vec<Option<usize>> = incoming
        .iter()
        .map(|new| {
            let id = new.canonical_id.as_ref()?;
            let found = (0..old.len())
                .find(|i| !matched.contains(i) && old[*i].canonical_id.as_ref() == Some(id));
            matched.extend(found);
            found
        })
        .collect();
    for (new, by_id) in incoming.into_iter().zip(by_id) {
        let found = by_id.or_else(|| {
            let id = new.canonical_id.as_ref();
            let mut open = (0..old.len()).filter(|i| !matched.contains(i));
            // Two entries with different ids are not the same, whatever their names.
            open.find(|&i| {
                let ids_differ = id.is_some() && old[i].canonical_id.is_some();
                old[i].name == new.name && !ids_differ
            })
        });
        let Some(found) = found else {
            merged.push(DlcEntry {
                owned: false,
                installed: false,
                ..new
            });
            continue;
        };
        matched.insert(found);
        let entry = &mut merged[found];
        take(&mut entry.canonical_id, new.canonical_id, replace);
        take_text(&mut entry.description, new.description, replace);
        take(&mut entry.size_bytes, new.size_bytes, replace);
        take(&mut entry.released_on, new.released_on, replace);
        take(&mut entry.header, new.header, replace);
        if replace {
            entry.name = new.name;
        }
    }
    merged
}

/// Achievements are matched by api name. With `replace` the provider's order is taken, with
/// the ones it leaves out after. `hidden_sent` names those that said whether they are hidden.
pub(crate) fn achievements(
    old: &[AchievementDefinition],
    incoming: Vec<AchievementDefinition>,
    hidden_sent: &HashSet<String>,
    replace: bool,
) -> Vec<AchievementDefinition> {
    let fill = |mine: &AchievementDefinition, new: AchievementDefinition| {
        let mut entry = mine.clone();
        take_text(&mut entry.description, new.description, replace);
        take(&mut entry.global_percent, new.global_percent, replace);
        take(&mut entry.icon, new.icon, replace);
        take(&mut entry.icon_locked, new.icon_locked, replace);
        if replace {
            entry.name = new.name;
            if hidden_sent.contains(&new.api_name) {
                entry.hidden = new.hidden;
            }
        }
        entry
    };
    if !replace {
        let mut merged = old.to_vec();
        for new in incoming {
            match merged.iter_mut().find(|m| m.api_name == new.api_name) {
                Some(mine) => *mine = fill(mine, new),
                None => merged.push(new),
            }
        }
        return merged;
    }
    let listed: HashSet<String> = incoming.iter().map(|a| a.api_name.clone()).collect();
    let mut merged: Vec<_> = incoming
        .into_iter()
        .map(
            |new| match old.iter().find(|m| m.api_name == new.api_name) {
                Some(mine) => fill(mine, new),
                None => new,
            },
        )
        .collect();
    let unlisted = old.iter().filter(|m| !listed.contains(&m.api_name));
    merged.extend(unlisted.cloned());
    merged
}

/// Writes launch actions and save paths, and returns what of them was skipped. A game that
/// isn't installed here takes neither: a guess written now would shadow what a download
/// delivers.
pub(crate) fn launch_details(
    game: &mut GameEntity,
    actions: Vec<LaunchAction>,
    save_paths: Vec<SavePathRule>,
    replace: bool,
    restore_pending: bool,
) -> lapis_store::Result<Vec<String>> {
    let installed = game.is_installed_here();
    let mut skipped = Vec::new();
    if !actions.is_empty() {
        if !installed {
            skipped.push("actions".to_owned());
        } else if replace || game.actions.is_empty() {
            game.actions = actions;
            follow_actions(game)?;
        }
    }
    if !save_paths.is_empty() {
        if !installed {
            skipped.push("savePaths".to_owned());
        } else if replace || game.save_paths.is_empty() {
            // New rules would strand a restore, whose targets came from the old ones.
            if game.state.is_running() || restore_pending {
                skipped.push("savePaths".to_owned());
            } else {
                game.save_paths = save_paths;
            }
        }
    }
    Ok(skipped)
}

#[cfg(test)]
#[path = "refresh_rules_tests.rs"]
mod tests;
