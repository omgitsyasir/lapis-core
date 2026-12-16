//! What a pack's `prepare` is told about the game, all from the store.

use std::path::Path;

use lapis_domain::{Achievement, CanonicalId, GameEntity, host_language_key, store_identity_key};
use lapis_extensions::{PrepareAchievement, PrepareDlc, PrepareRequest};
use lapis_launch::OverlayRefusal;
use lapis_store::Store;
use uuid::Uuid;

use crate::media::MEDIA_FOLDER;
use crate::saves::is_platform;

/// The params of a `prepare` for the game `game_id`. Blocking.
pub(crate) fn prepare_request(
    store: &Store,
    data_dir: &Path,
    game_id: Uuid,
    install_dir: &Path,
    staging_dir: &Path,
    target_dirs: Vec<String>,
) -> Result<PrepareRequest, OverlayRefusal> {
    let read = |e: lapis_store::StoreError| failed(e.to_string());
    let game = store
        .game(game_id)
        .map_err(read)?
        .ok_or_else(|| failed(format!("game {game_id} is gone")))?;
    let media = data_dir.join(MEDIA_FOLDER);
    let achievements = store
        .achievements(game_id)
        .map_err(read)?
        .into_iter()
        .map(|a| achievement(a, &media))
        .collect();
    let namespace = game.canonical_id.namespace().to_owned();
    let store_identity = match is_platform(&namespace) {
        true => store
            .setting(&store_identity_key(&namespace))
            .map_err(read)?,
        false => None,
    };
    Ok(PrepareRequest {
        game_id: game_id.to_string(),
        canonical_id: game.canonical_id.clone(),
        title: game.title.clone(),
        install_dir: install_dir.to_path_buf(),
        staging_dir: staging_dir.to_path_buf(),
        target_dirs,
        metadata: serde_json::to_value(&game.metadata).map_err(|e| failed(e.to_string()))?,
        achievements,
        // No provider supplies stat definitions yet.
        stats: Vec::new(),
        dlc: dlc(&game),
        language: store.setting(&host_language_key()).map_err(read)?,
        store_identity,
    })
}

/// The icon is the absolute path of its cached file, when that exists.
fn achievement(achievement: Achievement, media: &Path) -> PrepareAchievement {
    let definition = achievement.definition;
    let icon_path = definition
        .icon
        .as_ref()
        .and_then(|icon| icon.local_path.as_deref())
        .map(|path| media.join(path))
        .filter(|path| path.is_file());
    PrepareAchievement {
        api_name: definition.api_name,
        name: definition.name,
        description: definition.description,
        hidden: definition.hidden,
        icon_path,
        unlocked_at: achievement.progress.unlocked_at,
    }
}

/// The game's DLC that has a canonical id; the store id is its key when it is on the
/// game's own store.
fn dlc(game: &GameEntity) -> Vec<PrepareDlc> {
    let namespace = game.canonical_id.namespace();
    game.dlc
        .iter()
        .filter_map(|entry| {
            let id: &CanonicalId = entry.canonical_id.as_ref()?;
            Some(PrepareDlc {
                canonical_id: id.clone(),
                store_id: (id.namespace() == namespace).then(|| id.key().to_owned()),
                name: Some(entry.name.clone()).filter(|name| !name.is_empty()),
                owned: entry.owned,
            })
        })
        .collect()
}

fn failed(reason: String) -> OverlayRefusal {
    OverlayRefusal {
        code: "overlay.prepareFailed",
        message: format!("the overlay's prepare failed: {reason}"),
    }
}
