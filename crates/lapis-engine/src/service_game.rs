//! What a `Service` is told about a game (`getGame`, Since 0.1.0-beta.10): the library's
//! view of it, as the player sees it. Optional members are absent, never `null`.

use std::collections::BTreeMap;
use std::path::{Path, absolute};

use lapis_domain::{ArtworkImage, EffectiveDetails, GameEntity};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::Result;
use crate::engine::Inner;
use crate::game_settings::effective_game_extension_settings_in;
use crate::library_error::game_not_found;

/// The namespaces that are the engine's own and name no provider.
const OWN_NAMESPACES: [&str; 2] = ["local", "lapis-tree-v1"];

/// The game's id at each provider that knows it: `{namespace: key}`. The merged aliases are
/// not added.
pub(crate) fn provider_ids(game: &GameEntity) -> BTreeMap<String, String> {
    let id = &game.canonical_id;
    let mut ids = BTreeMap::new();
    if !OWN_NAMESPACES.contains(&id.namespace()) {
        ids.insert(id.namespace().to_owned(), id.key().to_owned());
    }
    ids
}

/// The result of `getGame` for `game_id`, on behalf of `extension_id`. Run it off the async
/// threads. Errors: `game.notFound`.
pub(crate) fn get_game(inner: &Inner, extension_id: &str, game_id: Uuid) -> Result<Value> {
    let game = inner
        .store
        .game(game_id)?
        .ok_or_else(|| game_not_found(game_id))?;
    let effective = EffectiveDetails::of(&game);
    let mut out = Map::new();
    out.insert("gameId".into(), json!(game_id));
    out.insert("title".into(), json!(effective.title));
    if effective.sort_title != effective.title {
        out.insert("sortTitle".into(), json!(effective.sort_title));
    }
    if let Some(platform) = game.metadata.platforms.first() {
        out.insert("platform".into(), json!(platform));
    }
    out.insert("tags".into(), json!(effective.tags));
    out.insert("collections".into(), json!(game.metadata.collections));
    out.insert("links".into(), links(&game));
    out.insert("providerIds".into(), json!(provider_ids(&game)));
    out.insert("artwork".into(), artwork(&inner.media_root(), &effective));
    out.insert("playtime".into(), playtime(&effective));

    let achievements = inner.store.achievements(game_id)?;
    let unlocked = achievements
        .iter()
        .filter(|a| a.progress.unlocked_at.is_some())
        .count();
    out.insert(
        "achievements".into(),
        json!({"unlocked": unlocked, "total": achievements.len()}),
    );

    let name = inner
        .store
        .devices()?
        .into_iter()
        .find(|d| d.device_id == inner.device_id)
        .and_then(|d| d.value)
        .map(|v| v.name)
        .unwrap_or_default();
    out.insert(
        "device".into(),
        json!({"deviceId": inner.device_id, "name": name}),
    );

    let settings = effective_game_extension_settings_in(inner, game_id, extension_id)?;
    out.insert("settings".into(), Value::Object(settings));
    Ok(Value::Object(out))
}

fn links(game: &GameEntity) -> Value {
    let mut links = Vec::new();
    if let Some(url) = &game.metadata.store_url {
        links.push(json!({"kind": "store", "url": url}));
    }
    if let Some(url) = &game.metadata.website {
        links.push(json!({"kind": "website", "url": url}));
    }
    for link in &game.user.links {
        links.push(json!({"kind": "other", "label": link.label, "url": link.url}));
    }
    Value::Array(links)
}

fn artwork(root: &Path, effective: &EffectiveDetails) -> Value {
    let mut out = Map::new();
    let named = [
        ("cover", &effective.cover),
        ("hero", &effective.background),
        ("icon", &effective.icon),
        ("logo", &effective.logo),
    ];
    for (name, image) in named {
        if let Some(found) = image_of(root, image) {
            out.insert(name.to_owned(), found);
        }
    }
    Value::Object(out)
}

/// `{url?, path?}`; `None` when the image has neither.
fn image_of(root: &Path, image: &Option<ArtworkImage>) -> Option<Value> {
    let image = image.as_ref()?;
    let mut out = Map::new();
    if let Some(url) = &image.remote_url {
        out.insert("url".into(), json!(url));
    }
    if let Some(local) = &image.local_path {
        let joined = root.join(local);
        let full = absolute(&joined).unwrap_or(joined);
        if let Some(text) = full.to_str() {
            out.insert("path".into(), json!(text));
        }
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

/// The stored totals with the player's overrides, never a live run.
fn playtime(effective: &EffectiveDetails) -> Value {
    let mut out = Map::new();
    out.insert("totalSeconds".into(), json!(effective.playtime_seconds));
    out.insert("sessionCount".into(), json!(effective.play_count));
    if let Some(last) = effective.last_played {
        out.insert("lastPlayedAtMs".into(), json!(last.timestamp_millis()));
    }
    Value::Object(out)
}

#[cfg(test)]
#[path = "service_game_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "service_game_live_tests.rs"]
mod live_tests;
