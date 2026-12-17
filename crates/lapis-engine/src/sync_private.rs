//! The private datasets across the passes of one instance (`protocol/v1/lapis-sync.md` §6.8).
//! While it does not carry them, pulls refuse their ops and pushes go past them; once it does
//! (a `status` says `endToEnd`, or its manifest changed), both start over, once.

use std::sync::Arc;

use lapis_domain::Dataset;

use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::sync_work::PassFail;

/// Called with what the instance carries before a pass moves its cursor or push position.
/// True when both were just restarted, so what the caller read of them is stale.
pub(crate) async fn settle_private(
    inner: &Arc<Inner>,
    remote_id: &str,
    carried: &[Dataset],
) -> Result<bool, PassFail> {
    let id = remote_id.to_owned();
    let private = carried.iter().any(|d| d.is_private());
    let restarted = blocking(inner, move |inner| {
        if private {
            return Ok(inner.store.restart_for_private(&id)?);
        }
        inner.store.note_private_skipped(&id)?;
        Ok(false)
    })
    .await?;
    Ok(restarted)
}
