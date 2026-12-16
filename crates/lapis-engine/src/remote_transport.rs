//! A sync instance served by a `Remote` sidecar: [`SyncTransport`] over its process
//! (`protocol/v1/lapis-sync.md` §6.4).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Weak};

use lapis_domain::{Dataset, RemoteState};
use lapis_extensions::{
    MAX_HAS_BLOBS, Progress, get_blob_params, get_blob_result, has_blobs_params, has_blobs_result,
    pull_ops_params, pull_ops_result, push_ops_params, push_ops_result, put_blob_params,
    remote_params, status_result,
};
use serde_json::Value;
use uuid::Uuid;

use crate::engine::Inner;
use crate::remote_call::store_status;
use crate::remote_codes::NOT_RUNNING;
use crate::remote_ctx::Ctx;
use crate::remote_staging as staging;
use crate::sync_transport::{
    ProgressFn, PulledPage, SyncTransport, TransportError, TransportFuture, TransportState,
    TransportStatus,
};

pub(crate) const FAILED: &str = "remote.failed";

#[derive(Debug)]
pub(crate) struct RemoteTransport {
    inner: Weak<Inner>,
    remote_id: String,
    name: String,
}

pub(crate) fn bad(why: impl ToString) -> TransportError {
    TransportError {
        code: FAILED.to_owned(),
        message: why.to_string(),
        retryable: false,
    }
}

impl RemoteTransport {
    /// The transport of `instance`; a rename makes a new one.
    pub(crate) fn new(inner: &Arc<Inner>, remote_id: &str, name: &str) -> Self {
        Self {
            inner: Arc::downgrade(inner),
            remote_id: remote_id.to_owned(),
            name: name.to_owned(),
        }
    }

    fn ctx(&self) -> Result<Ctx, TransportError> {
        let gone = || TransportError {
            code: NOT_RUNNING.to_owned(),
            message: "the sync instance is gone".to_owned(),
            retryable: false,
        };
        let inner = self.inner.upgrade().ok_or_else(gone)?;
        let instance = inner.remotes.instance(&self.remote_id).ok_or_else(gone)?;
        let extension = instance.extension();
        Ok(Ctx {
            inner,
            instance,
            extension,
        })
    }
}

fn transport_state(state: RemoteState) -> TransportState {
    match state {
        RemoteState::Ok => TransportState::Ok,
        RemoteState::Degraded => TransportState::Degraded,
        RemoteState::Offline => TransportState::Offline,
        RemoteState::AuthRequired => TransportState::AuthRequired,
        RemoteState::Locked => TransportState::Locked,
        RemoteState::Error => TransportState::Error,
    }
}

impl SyncTransport for RemoteTransport {
    fn remote_id(&self) -> &str {
        &self.remote_id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn datasets(&self) -> Vec<Dataset> {
        let instance = self
            .inner
            .upgrade()
            .and_then(|i| i.remotes.instance(&self.remote_id));
        instance.map(|i| i.datasets()).unwrap_or_default()
    }

    fn status(&self) -> TransportFuture<'_, TransportStatus> {
        Box::pin(async move {
            let ctx = self.ctx()?;
            let value = ctx
                .call("status", remote_params(&ctx.remote_id()), None)
                .await?;
            let status = status_result(&value).map_err(bad)?;
            let mapped = TransportStatus {
                state: transport_state(status.state),
                code: status.code.clone(),
            };
            store_status(&ctx.inner, &ctx.instance, status).await;
            Ok(mapped)
        })
    }

    fn pull(&self, cursor: Option<String>, limit: u32) -> TransportFuture<'_, PulledPage> {
        Box::pin(async move {
            let ctx = self.ctx()?;
            let id = ctx.remote_id();
            let params = pull_ops_params(&id, cursor.as_deref(), limit);
            let mut answer = ctx.call("pullOps", params, None).await;
            if cursor.is_some()
                && let Err(error) = &answer
                && error.code == "remote.cursor-expired"
            {
                let again = pull_ops_params(&id, None, limit);
                answer = ctx.call("pullOps", again, None).await;
            }
            let page = pull_ops_result(&answer?).map_err(bad)?;
            Ok(PulledPage {
                ops: page.ops,
                cursor: page.cursor,
                more: page.more,
            })
        })
    }

    fn push(&self, batch_id: Uuid, ops: Vec<Value>) -> TransportFuture<'_, ()> {
        Box::pin(async move {
            let ctx = self.ctx()?;
            let params = push_ops_params(&ctx.remote_id(), batch_id, &ops);
            push_ops_result(&ctx.call("pushOps", params, None).await?).map_err(bad)?;
            Ok(())
        })
    }

    fn has_blobs(&self, hashes: Vec<String>) -> TransportFuture<'_, BTreeSet<String>> {
        Box::pin(async move {
            let ctx = self.ctx()?;
            let mut present = BTreeSet::new();
            for chunk in hashes.chunks(MAX_HAS_BLOBS) {
                let params = has_blobs_params(&ctx.remote_id(), chunk).map_err(bad)?;
                let value = ctx.call("hasBlobs", params, None).await?;
                present.extend(has_blobs_result(&value, chunk).map_err(bad)?);
            }
            Ok(present)
        })
    }

    fn put_blob(&self, hash: String, size: u64, path: PathBuf) -> TransportFuture<'_, ()> {
        Box::pin(async move {
            let ctx = self.ctx()?;
            if size > ctx.instance.blob_limit() {
                return Err(TransportError {
                    code: "remote.too-large".to_owned(),
                    message: format!("blob {hash} has {size} bytes, over the limit of this remote"),
                    retryable: false,
                });
            }
            let root = staging::root(&ctx.inner, &ctx.extension, &ctx.remote_id());
            let name = hash.clone();
            let staged =
                crate::blocking_count::spawn(move || staging::stage_up(&root, &path, &name))
                    .await
                    .map_err(bad)?
                    .map_err(bad)?;
            let params = put_blob_params(&ctx.remote_id(), &hash, size, &staged).map_err(bad)?;
            let done = ctx.call("putBlob", params, None).await;
            // Only tidying: the next pass empties the folder.
            let _ = std::fs::remove_file(&staged);
            done.map(drop)
        })
    }

    fn get_blob(
        &self,
        hash: String,
        dest: PathBuf,
        progress: ProgressFn,
    ) -> TransportFuture<'_, ()> {
        Box::pin(async move {
            let ctx = self.ctx()?;
            let root = staging::root(&ctx.inner, &ctx.extension, &ctx.remote_id());
            let staged = {
                let root = root.clone();
                crate::blocking_count::spawn(move || staging::down_path(&root))
                    .await
                    .map_err(bad)?
                    .map_err(bad)?
            };
            let params = get_blob_params(&ctx.remote_id(), &hash, &staged).map_err(bad)?;
            let tell: lapis_extensions::ProgressFn =
                Arc::new(move |p: Progress| progress(p.bytes_done, p.bytes_total));
            let answer = ctx.call("getBlob", params, Some(tell)).await;
            let limit = ctx.instance.blob_limit();
            let taken = crate::blocking_count::spawn(move || {
                // A sidecar that failed may still have left a file.
                match answer {
                    Ok(value) => get_blob_result(&value)
                        .map_err(bad)
                        .and_then(|_| staging::take_down(&staged, &dest, limit).map_err(bad)),
                    Err(error) => {
                        let _ = std::fs::remove_file(&staged);
                        Err(error)
                    }
                }
            })
            .await
            .map_err(bad)?;
            taken.map(drop)
        })
    }
}

#[cfg(test)]
#[path = "remote_transport_tests.rs"]
mod tests;
