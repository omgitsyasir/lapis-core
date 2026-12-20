//! What gets a game's files: the [`AcquisitionProvider`] trait and what it is handed.

use std::fmt;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use lapis_domain::{CanonicalId, DeliveredContent, GameVersion, TreeHash};
use tokio::sync::watch;
use uuid::Uuid;

const LOG_LINES: usize = 50;

pub type ProviderFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Delivery, ProviderError>> + Send + 'a>>;

/// Fetches a game's files into a staging folder.
///
/// Implementations must be cancel-safe: the future may be dropped at any await, after which
/// a later call with the same staging folder continues. It must not block the async thread,
/// and it must kill its child processes when dropped.
pub trait AcquisitionProvider: fmt::Debug + Send + Sync {
    /// The driver key it serves; `depot` also serves `depot.anything`.
    fn key(&self) -> &str;

    fn acquire(&self, context: AcquisitionContext) -> ProviderFuture<'_>;
}

#[derive(Debug)]
pub struct AcquisitionContext {
    pub job_id: Uuid,
    pub canonical_id: CanonicalId,
    pub title: String,
    /// Already created, and the only place the provider may write.
    pub staging_dir: PathBuf,
    pub driver_state: Option<String>,
    pub attempt: u32,
    /// Read-only folder of the game's current install when this job updates it in place
    /// (`None` for a fresh install or when the destination is a different folder).
    pub existing_install_dir: Option<PathBuf>,
    /// The build the host recorded for the game (`None` when unknown). Additive delta hint:
    /// a provider may compare it with the target manifests to report what changed.
    pub installed_version: Option<GameVersion>,
    pub progress: ProgressReporter,
    pub cancel: CancelSignal,
}

/// What a provider that succeeded says about the files.
#[derive(Debug, Clone, Default)]
pub struct Delivery {
    pub expected_tree_hash: Option<TreeHash>,
    pub content: DeliveredContent,
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("{code}: {message}")]
pub struct ProviderError {
    /// Stable and machine-readable.
    pub code: String,
    pub message: String,
    pub retryable: bool,
    /// What the player can do about it.
    pub action: Option<String>,
}

/// The latest a provider has reported.
#[derive(Debug, Clone, Default)]
pub struct Progress {
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub bytes_per_second: Option<f64>,
    pub log_tail: Vec<String>,
    pub driver_state: Option<String>,
    /// Counts changes, so an unchanged report isn't published again.
    pub revision: u64,
}

/// Where a provider reports to. No call blocks on IO.
#[derive(Debug, Clone, Default)]
pub struct ProgressReporter {
    shared: Arc<Mutex<Progress>>,
}

impl ProgressReporter {
    pub(crate) fn new(progress: Progress) -> Self {
        Self {
            shared: Arc::new(Mutex::new(progress)),
        }
    }

    pub fn report(&self, bytes_done: u64, bytes_total: Option<u64>, per_second: Option<f64>) {
        self.update(|p| {
            p.bytes_done = bytes_done;
            p.bytes_total = bytes_total;
            p.bytes_per_second = per_second;
        });
    }

    /// Adds a line of output; only the newest 50 are kept.
    pub fn log(&self, line: impl Into<String>) {
        let line = line.into();
        self.update(|p| {
            p.log_tail.push(line);
            let excess = p.log_tail.len().saturating_sub(LOG_LINES);
            p.log_tail.drain(..excess);
        });
    }

    /// Detail to hand back on a resume, opaque to the manager.
    pub fn set_driver_state(&self, state: impl Into<String>) {
        let state = state.into();
        self.update(|p| p.driver_state = Some(state));
    }

    /// What has been reported so far.
    pub fn snapshot(&self) -> Progress {
        self.shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn update(&self, change: impl FnOnce(&mut Progress)) {
        let mut progress = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut progress);
        progress.revision += 1;
    }
}

/// Raised when the transfer is paused, cancelled or shut down.
#[derive(Debug, Clone)]
pub struct CancelSignal(watch::Receiver<bool>);

impl CancelSignal {
    /// A signal and what raises it: send `true` to cancel.
    pub fn new() -> (watch::Sender<bool>, Self) {
        let (sender, receiver) = watch::channel(false);
        (sender, Self(receiver))
    }

    pub fn is_cancelled(&self) -> bool {
        *self.0.borrow()
    }

    /// Returns once the provider should stop.
    pub async fn cancelled(&mut self) {
        // A dropped sender means nobody is waiting for the result either.
        let _ = self.0.wait_for(|cancelled| *cancelled).await;
    }
}
