//! How a sync state is told to a game (`protocol/v1/lapis-sync.md` §5.5).

use lapis_rpc::types::is_stable_code;

use crate::sync_dto::{SyncEventError, SyncEventState};

/// What the event says, as a connection is told it: `None` for a state the game is not told.
pub(crate) fn told_state(
    state: SyncEventState,
    error: Option<&SyncEventError>,
) -> Option<(&'static str, Option<String>)> {
    let code = |fallback: &str| {
        let wanted = error.map(|e| e.code.as_str()).unwrap_or(fallback);
        // Never a message, and nothing that is not a stable code.
        Some(wanted)
            .filter(|c| is_stable_code(c))
            .map(str::to_owned)
    };
    match state {
        SyncEventState::Syncing => Some(("syncing", None)),
        SyncEventState::Synced | SyncEventState::Degraded => Some(("synced", None)),
        SyncEventState::Offline => Some(("offline", None)),
        SyncEventState::Error => Some(("error", code("remote.error"))),
        SyncEventState::AuthRequired => Some(("error", code("remote.auth-required"))),
        SyncEventState::Locked => Some(("error", code("remote.locked"))),
        SyncEventState::Idle => None,
    }
}
