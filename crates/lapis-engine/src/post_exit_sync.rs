//! The engine's part of the post-exit sync (`protocol/v1/lapis-sync.md` §5.5): the launcher
//! calls it inside the clean-up after a run, and it syncs that game's saves.

use std::sync::{Arc, OnceLock, Weak};

use lapis_launch::{PostExitFuture, PostExitSync};
use uuid::Uuid;

use crate::engine::Inner;
use crate::sync_conductor::post_exit;

/// The engine's inner state, handed out before it exists: the launcher and the forwarder are
/// built first and need to reach it later. Holds it weakly, so it never keeps an engine alive.
#[derive(Debug, Default)]
pub(crate) struct Late(OnceLock<Weak<Inner>>);

impl Late {
    pub(crate) fn set(&self, inner: &Arc<Inner>) {
        // Set once, when the engine is assembled.
        let _ = self.0.set(Arc::downgrade(inner));
    }

    pub(crate) fn get(&self) -> Option<Arc<Inner>> {
        self.0.get().and_then(Weak::upgrade)
    }
}

#[derive(Debug)]
pub(crate) struct EnginePostExit(pub Arc<Late>);

impl PostExitSync for EnginePostExit {
    fn after_exit(&self, game_id: Uuid) -> PostExitFuture {
        let late = Arc::clone(&self.0);
        Box::pin(async move {
            let Some(inner) = late.get() else { return };
            // Holds shutdown off for as long as the sync runs; shutdown makes it give up.
            let Ok(_permit) = inner.enter() else { return };
            post_exit(inner, game_id).await;
        })
    }
}

#[cfg(test)]
#[path = "post_exit_sync_tests.rs"]
mod tests;
