//! The pull half of a pass (`protocol/v1/lapis-sync.md` §6.6, step 2): every page since the
//! stored cursor is applied, then its cursor stored.

use std::sync::Arc;

use lapis_domain::MAX_BATCH_OPS;

use crate::engine::Inner;
use crate::sync_effects::{blocking, merge};
use crate::sync_private::settle_private;
use crate::sync_transport::SyncTransport;
use crate::sync_work::{PassFail, PassWork};

pub(crate) async fn pull(
    inner: &Arc<Inner>,
    transport: &dyn SyncTransport,
    work: &mut PassWork,
) -> Result<(), PassFail> {
    let remote_id = transport.remote_id().to_owned();
    let limit = u32::try_from(MAX_BATCH_OPS).unwrap_or(u32::MAX);
    loop {
        let id = remote_id.clone();
        let state = blocking(inner, move |inner| Ok(inner.store.remote_state(&id)?)).await?;
        // Read after the state: a change that restarts the pull is then seen here, or refuses
        // the cursor below.
        let carried = transport.datasets();
        if settle_private(inner, &remote_id, &carried).await? {
            continue;
        }
        let page = transport.pull(state.cursor.clone(), limit).await?;
        let count = u32::try_from(page.ops.len()).unwrap_or(u32::MAX);
        let (id, ops) = (remote_id.clone(), page.ops.clone());
        let applied = merge(inner, &remote_id, &page.ops, move |store| {
            let (received, report) = store.receive_pulled(&id, &ops)?;
            Ok((Some(received), report))
        })
        .await?;
        work.pulled += count;
        work.applied += applied.report.applied;
        work.conflicts
            .extend(applied.report.conflicts_detected.iter().cloned());
        work.moved.extend(&applied.report.changed_games);
        work.announced.extend(&applied.report.changed_games);
        let (id, cursor) = (remote_id.clone(), page.cursor.clone());
        let generation = state.push_generation;
        let moved = blocking(inner, move |inner| {
            Ok(inner.store.advance_cursor(&id, &cursor, generation)?)
        })
        .await?;
        if !moved {
            // A restart came during this pass: the next one pulls from there.
            return Ok(());
        }
        // A page that brings nothing new must not keep the pass here for good.
        let stuck = page.ops.is_empty() && state.cursor.as_deref() == Some(page.cursor.as_str());
        if !page.more || stuck {
            return Ok(());
        }
    }
}
