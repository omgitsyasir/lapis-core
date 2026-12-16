//! What the notifier tells a run beyond the sync states it sees change: a connection that
//! arrives while a dataset is not `synced`, and a save conflict.

use lapis_domain::Dataset;
use lapis_rpc::Notification;
use lapis_rpc::types::{ConflictDetectedNotice, MAX_SYNC_NAME};
use tokio::time::Instant;
use uuid::Uuid;

use super::SyncNotifier;

impl SyncNotifier {
    /// What a connection of the game's run that has just said hello is told first: the current
    /// `syncStateChanged` of each dataset that is `syncing`, `error` or `offline`, in the order
    /// of the dataset names. A `synced` one is the quiet default and is not told. It counts as
    /// a send of the dataset in the once-a-second limit. Nothing for a run not known.
    pub(crate) fn opening(&self, game: Uuid) -> Vec<Notification> {
        let mut runs = self.runs();
        let Some(run) = runs.get_mut(&game) else {
            return Vec::new();
        };
        let now = Instant::now();
        let mut streams: Vec<_> = run.streams.iter_mut().collect();
        streams.sort_unstable_by_key(|(dataset, _)| **dataset);
        let mut told = Vec::new();
        for (_, stream) in streams {
            if let Some(current) = stream.current.clone().filter(|n| n.state != "synced") {
                stream.sent_at = Some(now);
                told.push(Notification::SyncStateChanged(current));
            }
        }
        told
    }

    /// A save conflict of the game's: its run is told at once, with no limit.
    pub(crate) async fn conflict(&self, game: Uuid, conflict_id: String) {
        if conflict_id.len() > MAX_SYNC_NAME {
            return;
        }
        self.remember(game).await;
        let token = self.runs().get(&game).map(|run| run.token.clone());
        if let Some(token) = token {
            let notice = ConflictDetectedNotice {
                dataset: Dataset::Saves.as_str().to_owned(),
                conflict_id,
            };
            self.server
                .notify(&token, &Notification::ConflictDetected(notice));
        }
    }
}

#[cfg(test)]
#[path = "ipc_sync_late_tests.rs"]
mod tests;
