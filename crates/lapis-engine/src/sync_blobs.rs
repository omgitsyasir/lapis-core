//! Moving blobs in (`protocol/v1/lapis-sync.md` §4, §6.6 step 3): what this device wants and
//! lacks, fetched through the transports, hashed again before it is kept.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use lapis_domain::{DiagnosticLevel, DiagnosticSource, SnapshotManifest, is_blob_hex};
use lapis_fs::{BlobStore, FsError, remove_file_if_exists};
use lapis_saves::SnapshotStore;
use lapis_store::Store;
use uuid::Uuid;

use crate::diagnostics::entry;
use crate::engine::Inner;
use crate::sync_effects::{blocking, reapply};
use crate::sync_transport::{BLOB_NOT_FOUND, BLOB_UNAVAILABLE, ProgressFn, SyncTransport};
use crate::sync_work::{PassFail, PassWork};
use crate::{EngineError, EngineEvent, Result};

/// The fewest time between two progress events of one fetch.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
const HAS_BLOBS_CHUNK: usize = 1000;

/// What came of asking one transport for a blob.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fetched {
    Stored,
    /// It did not hash to its name and was thrown away.
    Corrupt,
    /// The transport said it may have it later (`remote.blob-unavailable`).
    Unavailable,
    /// The transport does not hold it (`remote.blob-not-found`); the next one may.
    Absent,
}

/// The blobs this device wants and lacks: manifests, then the files of the manifests it has,
/// then config profile files and media.
pub(crate) fn missing_wanted(store: &Store, data_dir: &Path) -> Result<Vec<String>> {
    let wanted = store.wanted_blobs()?;
    let blobs = BlobStore::in_data_dir(data_dir);
    let snapshots =
        SnapshotStore::with_blobs(&data_dir.join("save-snapshots"), blobs.clone(), Uuid::nil());
    let mut out: Vec<String> = Vec::new();
    let mut add = |hash: String| {
        if !out.contains(&hash) {
            out.push(hash);
        }
    };
    let (absent, present): (Vec<_>, Vec<_>) = wanted
        .manifests
        .into_iter()
        .partition(|manifest| !blobs.contains(manifest));
    absent.into_iter().for_each(&mut add);
    for manifest in present {
        // A manifest that can't be read names nothing to fetch.
        snapshots
            .missing_blobs(&manifest)
            .unwrap_or_default()
            .into_iter()
            .for_each(&mut add);
    }
    for hash in wanted.blobs {
        if !blobs.contains(&hash) {
            add(hash);
        }
    }
    Ok(out)
}

/// Asks `transport` for the blob, into `.incoming/`, and keeps it when it hashes right.
pub(crate) async fn fetch_one(
    inner: &Arc<Inner>,
    transport: &dyn SyncTransport,
    hash: &str,
    progress: ProgressFn,
) -> std::result::Result<Fetched, PassFail> {
    let blobs = BlobStore::in_data_dir(&inner.data_dir);
    let dest = blobs.incoming_path()?;
    if let Err(error) = transport
        .get_blob(hash.to_owned(), dest.clone(), progress)
        .await
    {
        let _ = remove_file_if_exists(&dest);
        return match error.code.as_str() {
            BLOB_UNAVAILABLE => Ok(Fetched::Unavailable),
            BLOB_NOT_FOUND => Ok(Fetched::Absent),
            _ => Err(error.into()),
        };
    }
    match blobs.receive(&dest, hash) {
        Ok(_) => Ok(Fetched::Stored),
        Err(FsError::BlobCorrupt { expected, actual }) => {
            let message = format!("blob {expected} arrived as {actual} and was discarded");
            let (level, source) = (DiagnosticLevel::Warning, DiagnosticSource::Engine);
            let noted = entry(level, source, "sync.blobCorrupt", message, None);
            inner.log.record(vec![noted]).await;
            Ok(Fetched::Corrupt)
        }
        Err(error) => Err(error.into()),
    }
}

/// Step 3 of a pass: what `transport` has of what is wanted, then the files and profiles that
/// arrived are written, and the save histories that waited for blobs are looked at again.
pub(crate) async fn fetch_step(
    inner: &Arc<Inner>,
    transport: &dyn SyncTransport,
    work: &mut PassWork,
) -> std::result::Result<(), PassFail> {
    // The second round brings the files of the manifests the first one fetched.
    let mut any_stored = false;
    for _ in 0..2 {
        let missing =
            blocking(inner, |inner| missing_wanted(&inner.store, &inner.data_dir)).await?;
        if missing.is_empty() {
            break;
        }
        let mut present = BTreeSet::new();
        for chunk in missing.chunks(HAS_BLOBS_CHUNK) {
            present.extend(transport.has_blobs(chunk.to_vec()).await?);
        }
        let mut stored = false;
        for hash in missing.iter().filter(|hash| present.contains(*hash)) {
            let nothing: ProgressFn = Arc::new(|_, _| {});
            stored |= fetch_one(inner, transport, hash, nothing).await? == Fetched::Stored;
        }
        any_stored |= stored;
        if !stored {
            break;
        }
    }
    if any_stored {
        crate::user_documents::avatar_arrived(inner).await;
    }
    let waiting = inner.sync.take_waiting();
    blocking(inner, |inner| {
        let _ = crate::media_blobs::materialize_media(&inner.store, &inner.data_dir);
        let blobs = BlobStore::in_data_dir(&inner.data_dir);
        let _ = lapis_saves::materialize_profiles(&inner.store, &inner.data_dir, &blobs);
        Ok(())
    })
    .await?;
    for game in waiting {
        reapply(inner, Some(game)).await?;
    }
    let left = blocking(inner, |inner| missing_wanted(&inner.store, &inner.data_dir)).await?;
    work.missing_blobs = u32::try_from(left.len()).unwrap_or(u32::MAX);
    Ok(())
}

/// Progress of fetching one save's blobs, at most four events a second.
#[derive(Debug)]
struct FetchProgress {
    inner: Arc<Inner>,
    game_id: Uuid,
    save_id: String,
    total: u64,
    last: Mutex<Option<Instant>>,
}

impl FetchProgress {
    fn report(&self, done: u64, force: bool) {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if !force && last.is_some_and(|at| at.elapsed() < PROGRESS_EVERY) {
            return;
        }
        *last = Some(Instant::now());
        self.inner.publish(EngineEvent::SaveFetchProgress {
            game_id: self.game_id,
            save_id: self.save_id.clone(),
            bytes_done: done.min(self.total),
            bytes_total: self.total,
        });
    }
}

/// Gets `hash` through the transports in order: the first that holds it. `sync.blobMissing`
/// when none delivers; `data.retryable` when one said it may later.
async fn fetch_hash(
    inner: &Arc<Inner>,
    hash: &str,
    progress: Option<(&Arc<FetchProgress>, u64)>,
) -> Result<()> {
    let blobs = BlobStore::in_data_dir(&inner.data_dir);
    if blobs.contains(hash) {
        return Ok(());
    }
    let mut retryable = false;
    for transport in inner.sync.transports() {
        let held = transport.has_blobs(vec![hash.to_owned()]).await;
        if !held.is_ok_and(|held| held.contains(hash)) {
            continue;
        }
        let report: ProgressFn = match progress {
            Some((tracker, base)) => {
                let tracker = Arc::clone(tracker);
                Arc::new(move |done, _| tracker.report(base.saturating_add(done), false))
            }
            None => Arc::new(|_, _| {}),
        };
        match fetch_one(inner, &*transport, hash, report).await {
            Ok(Fetched::Stored) => return Ok(()),
            Ok(Fetched::Unavailable) => retryable = true,
            Ok(Fetched::Corrupt | Fetched::Absent) | Err(_) => {}
        }
    }
    Err(EngineError::blob_missing(hash, retryable))
}

/// Makes the manifest and every file of a save node local, announcing progress. Nothing to
/// do when they are all here.
pub(crate) async fn ensure_save(
    inner: &Arc<Inner>,
    game_id: Uuid,
    save_id: &str,
    manifest: &str,
) -> Result<()> {
    fetch_hash(inner, manifest, None).await?;
    let wanted = manifest.to_owned();
    let files = blocking(inner, move |inner| {
        let blobs = BlobStore::in_data_dir(&inner.data_dir);
        let bytes = blobs
            .read_verified(&wanted)
            .map_err(lapis_saves::SavesError::from)?;
        let parsed = serde_json::from_slice::<SnapshotManifest>(&bytes)
            .map_err(|_| lapis_saves::SavesError::CorruptSnapshot(wanted))?;
        let missing = parsed
            .files
            .into_iter()
            .filter(|file| is_blob_hex(&file.blake3) && !blobs.contains(&file.blake3));
        Ok(missing
            .map(|file| (file.blake3, file.size))
            .collect::<Vec<_>>())
    })
    .await?;
    if files.is_empty() {
        return Ok(());
    }
    let tracker = Arc::new(FetchProgress {
        inner: Arc::clone(inner),
        game_id,
        save_id: save_id.to_owned(),
        total: files.iter().map(|(_, size)| *size).sum(),
        last: Mutex::new(None),
    });
    let mut done = 0;
    for (hash, size) in files {
        fetch_hash(inner, &hash, Some((&tracker, done))).await?;
        done += size;
        tracker.report(done, false);
    }
    tracker.report(tracker.total, true);
    Ok(())
}
