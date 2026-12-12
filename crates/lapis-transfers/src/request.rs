//! What a client asks for, and the records that start from it.

use std::path::PathBuf;
use std::time::Duration;

use chrono::Utc;
use lapis_domain::{
    CanonicalId, GameEntity, GameMetadata, GameSource, TransferJob, TransferKind, TransferState,
    TransferStep, TreeHash,
};

#[derive(Debug, Clone)]
pub struct TransferConfig {
    pub max_concurrent: usize,
    pub progress_save_interval: Duration,
    pub event_interval: Duration,
    /// How long a provider has to return after being told to stop.
    pub cancel_grace: Duration,
    pub keep_completed: u32,
}

impl Default for TransferConfig {
    fn default() -> Self {
        Self {
            max_concurrent: 2,
            progress_save_interval: Duration::from_secs(2),
            event_interval: Duration::from_millis(250),
            cancel_grace: Duration::from_secs(10),
            keep_completed: 50,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TransferRequest {
    pub canonical_id: CanonicalId,
    pub title: String,
    pub source: GameSource,
    pub driver_key: String,
    pub kind: TransferKind,
    pub destination: PathBuf,
    /// Defaults to the source's manifest hash.
    pub expected_tree_hash: Option<TreeHash>,
    pub driver_state: Option<String>,
    /// For a record that doesn't exist yet.
    pub metadata: GameMetadata,
}

pub(crate) fn new_records(request: TransferRequest) -> (GameEntity, TransferJob) {
    let mut job = TransferJob::new(
        request.kind,
        request.source.kind,
        request.title.clone(),
        Utc::now(),
    );
    job.canonical_id = Some(request.canonical_id.clone());
    job.driver_key = request.driver_key;
    job.source_label.clone_from(&request.source.label);
    job.destination = request.destination.to_str().map(str::to_owned);
    job.driver_state = request.driver_state;
    job.expected_tree_hash = request.expected_tree_hash.or_else(|| {
        let hash = request.source.manifest_hash.clone()?;
        TreeHash::try_from(hash).ok()
    });
    job.steps = ["Downloading", "Finalizing"]
        .map(|name| TransferStep {
            name: name.to_owned(),
            state: TransferState::Queued,
            progress: None,
        })
        .into();

    let mut game = GameEntity::new(request.canonical_id, request.title);
    game.sources = vec![request.source];
    game.metadata = request.metadata;
    (game, job)
}
