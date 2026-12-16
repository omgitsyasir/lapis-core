//! Following a save history another device moved on (`protocol/v1/lapis-sync.md` §3.6): the
//! merge says whose node is ahead, this decides whether the files can follow.

use std::sync::Arc;

use lapis_domain::GameState;
use lapis_launch::{FastForward as Followed, LaunchRequest};
use lapis_store::FastForward;

use crate::engine::Inner;
use crate::sync_blobs::ensure_save;
use crate::sync_effects::{blocking, merge};

/// Fast-forwards each game whose node is ahead, where that is safe: the game is installed
/// here and not running, has no conflict, and the node's blobs are here or can be fetched.
/// What can't be done now is retried: a running game after it exits, missing blobs by the
/// next pass.
pub(crate) async fn run(inner: &Arc<Inner>, forwards: &[FastForward]) {
    for forward in forwards {
        follow(inner, forward).await;
    }
}

async fn follow(inner: &Arc<Inner>, forward: &FastForward) {
    let (game_id, node) = (forward.game_id, forward.node.clone());
    let looked = {
        let node = node.clone();
        blocking(inner, move |inner| {
            let Some(game) = inner.store.game(game_id)? else {
                return Ok(None);
            };
            if !inner.store.save_conflicts(Some(game_id))?.is_empty() {
                return Ok(None);
            }
            let manifest = inner
                .store
                .save_node(game_id, &node)?
                .map(|row| row.manifest);
            Ok(manifest.map(|manifest| (game.state, manifest)))
        })
        .await
    };
    let Ok(Some((state, manifest))) = looked else {
        return;
    };
    // A running game follows once it has exited.
    if state != GameState::Installed {
        return;
    }
    if ensure_save(inner, game_id, &node, &manifest).await.is_err() {
        inner.sync.wait_for_blobs(game_id);
        return;
    }
    let request = LaunchRequest {
        game_id,
        ..Default::default()
    };
    match inner.launcher.fast_forward(request, node, manifest).await {
        Ok(Followed::Restored) => inner.changed(game_id),
        Ok(Followed::Diverged { .. }) => {
            // The live saves were recorded as this device's own state: now it is a conflict.
            let _ = merge(inner, "fastForward", &[], move |store| {
                Ok((None, store.refresh_save_state(game_id)?))
            })
            .await;
        }
        Ok(Followed::NotHere) | Err(_) => {}
    }
}
