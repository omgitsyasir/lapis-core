//! `userIdentity`: who the player is on a store, for this game alone, and which id the game
//! goes by there.

use lapis_domain::{DiagnosticLevel, DiagnosticSource, StoreIdentity, is_store_id};
use lapis_launch::game_identity_key;
use lapis_rpc::types::{APP_ID_MISMATCH, PLATFORM_UNKNOWN, UserIdentityParams};
use lapis_rpc::{Refusal, Token};
use uuid::Uuid;

use crate::LapisEngine;
use crate::diagnostics::entry;
use crate::ipc_runs::Runs;

/// The `appId` a game gave and the canonical id it differs from.
type Mismatch = Option<(String, String)>;

/// Keeps what the game says the player is called on a store, for this game alone. The host's
/// own setting is never written. An `appId` goes on the run's open play session; one that is
/// not the key of the game's canonical id, on that id's own platform, is noted once a run.
pub(crate) async fn identify(
    engine: &LapisEngine,
    runs: &Runs,
    game_id: Uuid,
    token: &Token,
    identity: UserIdentityParams,
) -> Result<(), Refusal> {
    let account = identity.account_id.as_deref();
    if !is_store_id(&identity.user_id) || !account.is_none_or(is_store_id) {
        return Err(Refusal::INVALID_PARAMS);
    }
    let kept = engine.blocking(move |inner| {
        let Some(game) = inner.store.game(game_id)? else {
            return Ok(None);
        };
        let platform = identity.platform;
        let stores = game.save_paths.iter().filter_map(|r| r.store.as_deref());
        let mut known = std::iter::once(game.canonical_id.namespace()).chain(stores);
        if !known.any(|name| name.eq_ignore_ascii_case(&platform)) {
            return Ok(None);
        }
        let key = game_identity_key(&platform, game_id);
        let mismatch: Mismatch = identity.app_id.as_ref().and_then(|app_id| {
            let canonical = &game.canonical_id;
            let own = canonical.namespace().eq_ignore_ascii_case(&platform);
            (own && app_id != canonical.key()).then(|| (app_id.clone(), canonical.to_string()))
        });
        if let Some(app_id) = identity.app_id.as_deref() {
            let open = inner.store.list_open_sessions()?;
            if let Some(session) = open.into_iter().rfind(|s| s.game_id == game_id) {
                inner.store.set_session_app_id(session.id, Some(app_id))?;
            }
        }
        let identity = StoreIdentity {
            platform,
            user_id: identity.user_id,
            account_id: identity.account_id,
            display_name: identity.display_name,
        };
        inner.store.set_setting(&key, &identity)?;
        Ok(Some(mismatch))
    });
    let kept = kept.await.map_err(|error| Refusal::new(error.code))?;
    let Some(mismatch) = kept else {
        return Err(Refusal::new(PLATFORM_UNKNOWN));
    };
    if let Some((app_id, canonical)) = mismatch
        && runs.note_app_id(game_id, token)
    {
        let message = format!("the game says its id is '{app_id}', but it is '{canonical}' here");
        let level = DiagnosticLevel::Warning;
        let noted = entry(
            level,
            DiagnosticSource::Engine,
            APP_ID_MISMATCH,
            message,
            Some(game_id),
        );
        engine.inner().log.record(vec![noted]).await;
    }
    Ok(())
}

#[cfg(test)]
#[path = "ipc_identity_tests.rs"]
mod tests;
