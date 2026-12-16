//! The push half of a pass (`protocol/v1/lapis-sync.md` §6.6, step 4): the blobs the ops refer
//! to go first, then the ops, in batches, advancing the instance's position after each.

use std::collections::BTreeSet;
use std::sync::Arc;

use lapis_domain::{
    Dataset, MAX_BATCH_BYTES, MAX_BATCH_OPS, OpKind, SnapshotManifest, SyncOp, is_blob_hex,
};
use lapis_fs::BlobStore;
use lapis_store::LoggedOp;
use serde_json::Value;
use uuid::Uuid;

use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::sync_transport::SyncTransport;
use crate::sync_work::{PassFail, PassWork};

/// The most hashes one `has_blobs` asks about.
const HAS_BLOBS_CHUNK: usize = 1000;

/// The game an op is about (`protocol/v1/lapis-sync.md` §3 table).
pub(crate) fn op_game_id(op: &SyncOp) -> Option<Uuid> {
    let entity_game = |entity: &str| entity.get(..36).and_then(|id| Uuid::parse_str(id).ok());
    match OpKind::parse(&op.kind)? {
        OpKind::Game | OpKind::Alias | OpKind::AchievementDefinitions => {
            Uuid::parse_str(&op.entity).ok()
        }
        OpKind::Playtime | OpKind::Achievement | OpKind::SaveHead => entity_game(&op.entity),
        OpKind::Session | OpKind::ConfigProfile | OpKind::SaveNode => op
            .value
            .as_ref()
            .and_then(|value| value["gameId"].as_str())
            .and_then(|id| Uuid::parse_str(id).ok()),
        OpKind::SaveLabel | OpKind::Device => None,
    }
}

/// Every blob an op refers to that is stored here: a save node's manifest and the files it
/// lists, and the `{"blob": hex}` references of config profiles and media.
pub(crate) fn referenced_blobs(op: &SyncOp, blobs: &BlobStore) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let Some(value) = &op.value else {
        return found;
    };
    if op.kind == OpKind::SaveNode.as_str()
        && let Some(manifest) = value["manifest"].as_str().filter(|m| is_blob_hex(m))
    {
        found.insert(manifest.to_owned());
        let listed = blobs
            .read_verified(manifest)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<SnapshotManifest>(&bytes).ok());
        let files = listed.into_iter().flat_map(|parsed| parsed.files);
        found.extend(
            files
                .map(|file| file.blake3)
                .filter(|hash| is_blob_hex(hash)),
        );
    }
    scan_references(value, &mut found);
    found
}

fn scan_references(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            if let Some(blob) = map.get("blob").and_then(Value::as_str)
                && is_blob_hex(blob)
            {
                found.insert(blob.to_owned());
            }
            map.values().for_each(|inner| scan_references(inner, found));
        }
        Value::Array(items) => items.iter().for_each(|item| scan_references(item, found)),
        _ => {}
    }
}

/// `ops` cut into batches within the op and byte limits, each with save nodes before save
/// heads (the order a receiver can apply them in).
fn batches(ops: Vec<LoggedOp>) -> Vec<Vec<LoggedOp>> {
    let mut out: Vec<Vec<LoggedOp>> = Vec::new();
    let mut bytes = 0;
    for op in ops {
        let size = serde_json::to_vec(&op.op).map_or(0, |b| b.len());
        let full = out
            .last()
            .is_none_or(|batch| batch.len() >= MAX_BATCH_OPS || bytes + size > MAX_BATCH_BYTES);
        if full {
            out.push(Vec::new());
            bytes = 0;
        }
        bytes += size;
        if let Some(batch) = out.last_mut() {
            batch.push(op);
        }
    }
    for batch in &mut out {
        batch.sort_by_key(|op| u8::from(op.op.kind == OpKind::SaveHead.as_str()));
    }
    out
}

/// Pushes what `transport` has not been sent. A full pass walks the log by the instance's
/// position; a pass for some datasets sends those ops and moves the position only as far as
/// everything before it was sent.
pub(crate) async fn push(
    inner: &Arc<Inner>,
    transport: &dyn SyncTransport,
    datasets: &[Dataset],
    work: &mut PassWork,
) -> Result<(), PassFail> {
    let id = transport.remote_id().to_owned();
    let all = transport.datasets();
    if datasets.len() >= all.len() {
        loop {
            let (target, wanted) = (id.clone(), datasets.to_vec());
            let ops = blocking(inner, move |inner| {
                let limit = u32::try_from(MAX_BATCH_OPS).unwrap_or(u32::MAX);
                Ok(inner.store.pending_for_remote(&target, &wanted, limit)?)
            })
            .await?;
            if ops.is_empty() {
                return Ok(());
            }
            for batch in batches(ops) {
                let last = batch.iter().map(|op| op.seq).max().unwrap_or_default();
                push_batch(inner, transport, &batch, work).await?;
                let target = id.clone();
                blocking(inner, move |inner| {
                    Ok(inner.store.advance_pushed(&target, last)?)
                })
                .await?;
            }
        }
    }
    let (target, every) = (id.clone(), all);
    let (wanted, unfiltered) = blocking(inner, {
        let datasets = datasets.to_vec();
        move |inner| {
            let wanted = inner
                .store
                .pending_for_remote(&target, &datasets, u32::MAX)?;
            let everything = inner.store.pending_for_remote(&target, &every, u32::MAX)?;
            Ok((wanted, everything))
        }
    })
    .await?;
    let sent: BTreeSet<i64> = wanted.iter().map(|op| op.seq).collect();
    for batch in batches(wanted) {
        push_batch(inner, transport, &batch, work).await?;
    }
    let reached = unfiltered
        .iter()
        .map(|op| op.seq)
        .take_while(|seq| sent.contains(seq))
        .last();
    if let Some(seq) = reached {
        blocking(inner, move |inner| {
            Ok(inner.store.advance_pushed(&id, seq)?)
        })
        .await?;
    }
    Ok(())
}

async fn push_batch(
    inner: &Arc<Inner>,
    transport: &dyn SyncTransport,
    batch: &[LoggedOp],
    work: &mut PassWork,
) -> Result<(), PassFail> {
    let blobs = BlobStore::in_data_dir(&inner.data_dir);
    let wanted: BTreeSet<String> = batch
        .iter()
        .flat_map(|op| referenced_blobs(&op.op, &blobs))
        .filter(|hash| blobs.contains(hash))
        .collect();
    put_blobs(transport, &blobs, wanted).await?;
    let values = batch
        .iter()
        .map(|op| serde_json::to_value(&op.op))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| PassFail::internal(&error))?;
    transport.push(Uuid::new_v4(), values).await?;
    work.pushed += u32::try_from(batch.len()).unwrap_or(u32::MAX);
    work.moved
        .extend(batch.iter().filter_map(|op| op_game_id(&op.op)));
    Ok(())
}

/// Sends the blobs of `hashes` the instance lacks. A blob it won't take doesn't hold back
/// the ops; one it can't be asked about because it is unreachable does.
pub(crate) async fn put_blobs(
    transport: &dyn SyncTransport,
    blobs: &BlobStore,
    hashes: BTreeSet<String>,
) -> Result<(), PassFail> {
    let hashes: Vec<String> = hashes.into_iter().collect();
    for chunk in hashes.chunks(HAS_BLOBS_CHUNK) {
        let present = transport.has_blobs(chunk.to_vec()).await?;
        for hash in chunk.iter().filter(|hash| !present.contains(*hash)) {
            let Ok(path) = blobs.path(hash) else { continue };
            let Ok(size) = std::fs::metadata(&path).map(|m| m.len()) else {
                continue;
            };
            match transport.put_blob(hash.clone(), size, path).await {
                Ok(()) => {}
                Err(error) if error.retryable => return Err(error.into()),
                Err(_) => {}
            }
        }
    }
    Ok(())
}
