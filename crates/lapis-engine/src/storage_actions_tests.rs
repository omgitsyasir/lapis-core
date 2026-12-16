use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::time::{Duration, SystemTime};

use chrono::Utc;
use lapis_domain::{
    BlobRef, ConfigFileSwap, ConfigProfile, ConfigTarget, GameSourceKind, PendingCommit,
    ProtectionInfo, TransferJob, TransferKind, TransferState, TreeHash,
};
use lapis_fs::BlobStore;
use lapis_store::Store;
use uuid::Uuid;

use crate::EngineEvent;
use crate::test_support::{Bed, until};

const DAY: Duration = Duration::from_secs(86_400);

/// A blob last written `age` ago.
fn blob(bed: &Bed, content: &[u8], age: Duration) -> String {
    let blobs = BlobStore::in_data_dir(&bed.path("data"));
    let (hex, _) = blobs.put_bytes(content).unwrap();
    let file = fs::OpenOptions::new()
        .write(true)
        .open(blobs.path(&hex).unwrap())
        .unwrap();
    file.set_modified(SystemTime::now() - age).unwrap();
    hex
}

#[tokio::test]
async fn prune_snapshots_frees_unreferenced_old_blobs() {
    let bed = Bed::new();
    let game = bed.game(1);
    let (engine, _) = bed.open().await;
    let store = &engine.shared().store;
    let kept = blob(&bed, b"live profile copy", 3 * DAY);
    let mut profile = ConfigProfile::new("tv", ConfigTarget::Default);
    profile.files = vec![ConfigFileSwap {
        live_path: "video.ini".into(),
        stored_path: "video.ini".into(),
    }];
    let reference = BlobRef {
        blob: kept.clone(),
        size_bytes: 17,
        media_type: None,
    };
    let refs = BTreeMap::from([(
        profile.id,
        BTreeMap::from([("video.ini".to_owned(), reference)]),
    )]);
    store
        .set_config_profiles(game, std::slice::from_ref(&profile), &refs)
        .unwrap();
    let old = blob(&bed, b"nobody wants this", 3 * DAY);
    let young = blob(&bed, b"just written", Duration::from_secs(60));

    let freed = engine.prune_snapshots().await.unwrap();

    assert_eq!(freed, "nobody wants this".len() as u64);
    let blobs = BlobStore::in_data_dir(&bed.path("data"));
    assert!(!blobs.contains(&old));
    assert!(blobs.contains(&kept) && blobs.contains(&young));
    assert_eq!(engine.prune_snapshots().await.unwrap(), 0);
    engine.shutdown().await;
}

/// A job the way it is stored once it ended in `last`, with a file staged for it.
fn ended(bed: &Bed, store: &Store, last: TransferState, n: u64) -> TransferJob {
    let mut job = TransferJob::new(
        TransferKind::Depot,
        GameSourceKind::Depot,
        format!("Job {n}"),
        Utc::now(),
    );
    job.destination = Some(
        bed.path(&format!("games/{n}"))
            .to_string_lossy()
            .into_owned(),
    );
    store.save_transfer(&job).unwrap();
    for state in [TransferState::Running, last] {
        job.transition_to(state, Utc::now()).unwrap();
        store.save_transfer(&job).unwrap();
    }
    bed.put(&format!("games/.lapis-staging/{}/part", job.id), "staged");
    job
}

fn staged(bed: &Bed, job: &TransferJob) -> bool {
    bed.path(&format!("games/.lapis-staging/{}", job.id))
        .exists()
}

#[tokio::test]
async fn remove_finished_transfers_removes_ended_jobs_and_their_staging() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    let store = &engine.shared().store;
    let done = ended(&bed, store, TransferState::Completed, 1);
    let failed = ended(&bed, store, TransferState::Failed, 2);
    let cancelled = ended(&bed, store, TransferState::Cancelled, 3);

    assert_eq!(engine.remove_finished_transfers().await.unwrap(), 3);

    assert!(engine.jobs(10).await.unwrap().is_empty());
    assert!(!staged(&bed, &failed) && !staged(&bed, &cancelled));
    // A completed job's staging is not the job's to clean; its record is gone.
    assert!(engine.job(done.id).await.unwrap().is_none());
    assert_eq!(engine.remove_finished_transfers().await.unwrap(), 0);
    engine.shutdown().await;
}

#[tokio::test]
async fn interrupted_and_half_applied_jobs_stay() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    let store = &engine.shared().store;
    let interrupted = ended(&bed, store, TransferState::Interrupted, 1);
    let mut half = ended(&bed, store, TransferState::Failed, 2);
    half.pending_commit = Some(PendingCommit {
        tree_hash: TreeHash::from_hex(&"a".repeat(64)).unwrap(),
        install_size_bytes: 1,
        protection: ProtectionInfo::default(),
        replaces_existing: false,
    });
    store.save_transfer(&half).unwrap();
    let failed = ended(&bed, store, TransferState::Failed, 3);

    assert_eq!(engine.remove_finished_transfers().await.unwrap(), 1);

    let left: Vec<Uuid> = engine
        .jobs(10)
        .await
        .unwrap()
        .iter()
        .map(|j| j.id)
        .collect();
    assert_eq!(left.len(), 2);
    assert!(left.contains(&interrupted.id) && left.contains(&half.id));
    assert!(staged(&bed, &interrupted) && staged(&bed, &half));
    assert!(!staged(&bed, &failed));
    engine.shutdown().await;
}

#[tokio::test]
async fn remove_finished_transfers_emits_transfer_removed() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    let store = &engine.shared().store;
    let ids: Vec<Uuid> = [TransferState::Completed, TransferState::Failed]
        .into_iter()
        .zip(1..)
        .map(|(state, n)| ended(&bed, store, state, n).id)
        .collect();
    let mut events = engine.subscribe();

    engine.remove_finished_transfers().await.unwrap();

    let removed = Cell::new(0);
    let seen = until(&mut events, |event| {
        if matches!(event, EngineEvent::TransferRemoved { .. }) {
            removed.set(removed.get() + 1);
        }
        removed.get() == ids.len()
    })
    .await;
    for id in ids {
        assert!(seen.contains(&EngineEvent::TransferRemoved { id }));
    }
    engine.shutdown().await;
}
