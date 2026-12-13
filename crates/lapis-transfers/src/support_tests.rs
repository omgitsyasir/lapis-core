//! A scripted provider and a data folder to run a manager in.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_domain::{
    CanonicalId, DeliveredContent, GameEntity, GameMetadata, GameSource, GameSourceKind, GameState,
    LaunchAction, SavePathRule, TransferJob, TransferKind, TreeHash,
};
use lapis_store::{EngineLock, Store};
use tokio::sync::watch;

use crate::{
    AcquisitionContext, AcquisitionProvider, Delivery, ProviderError, ProviderFuture,
    RecoveryReport, StaticProviders, TransferConfig, TransferManager, TransferRequest,
};

pub(crate) type Files = &'static [(&'static str, &'static str)];

pub(crate) const V1: Files = &[("game.exe", "v1")];

/// What one call to the provider does.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    files: Files,
    content: DeliveredContent,
    gate: Option<watch::Receiver<bool>>,
    ignores_cancel: bool,
    panics: bool,
}

impl Plan {
    /// Writes `files` and reports a launch action.
    pub fn deliver(files: Files) -> Self {
        Self {
            files,
            content: DeliveredContent {
                actions: vec![LaunchAction::primary("Play", "game.exe")],
                ..Default::default()
            },
            ..Self::default()
        }
    }

    pub fn without_actions(mut self) -> Self {
        self.content.actions.clear();
        self
    }

    /// Reports `actions` instead of the default one.
    pub fn with_actions(mut self, actions: Vec<LaunchAction>) -> Self {
        self.content.actions = actions;
        self
    }

    pub fn saves_in(mut self, path: &str) -> Self {
        self.content.save_paths = vec![SavePathRule::file(path, Vec::new())];
        self
    }

    /// Writes its files, then waits for the returned sender to say `true`.
    pub fn gated(mut self) -> (Self, watch::Sender<bool>) {
        let (open, gate) = watch::channel(false);
        self.gate = Some(gate);
        (self, open)
    }

    pub fn ignoring_cancel(mut self) -> Self {
        self.ignores_cancel = true;
        self
    }

    pub fn panicking() -> Self {
        Self {
            panics: true,
            ..Self::default()
        }
    }
}

#[derive(Debug)]
pub(crate) struct Fake {
    store: Arc<Store>,
    plans: Mutex<VecDeque<Plan>>,
    /// The stored job as each call found it.
    pub seen: Mutex<Vec<Option<TransferJob>>>,
    pub dropped: Arc<AtomicUsize>,
}

impl Fake {
    pub fn calls(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

struct Dropped(Arc<AtomicUsize>);

impl Drop for Dropped {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl AcquisitionProvider for Fake {
    fn key(&self) -> &str {
        "fake"
    }

    fn acquire(&self, context: AcquisitionContext) -> ProviderFuture<'_> {
        let plan = self.plans.lock().unwrap().pop_front().unwrap_or_default();
        let stored = self.store.transfer(context.job_id).unwrap();
        self.seen.lock().unwrap().push(stored);
        let dropped = Dropped(Arc::clone(&self.dropped));
        Box::pin(async move {
            let _dropped = dropped;
            run(plan, context).await
        })
    }
}

async fn run(plan: Plan, mut context: AcquisitionContext) -> Result<Delivery, ProviderError> {
    assert!(!plan.panics, "the provider fell over");
    write_files(&context.staging_dir, plan.files);
    context.progress.report(1, Some(2), None);
    context.progress.log("fetching");
    if let Some(mut gate) = plan.gate {
        let opened = gate.wait_for(|open| *open);
        if plan.ignores_cancel {
            let _ = opened.await;
        } else {
            tokio::select! {
                _ = opened => {}
                () = context.cancel.cancelled() => {
                    return Err(ProviderError {
                        code: "fake.stopped".to_owned(),
                        message: "told to stop".to_owned(),
                        retryable: true,
                        action: None,
                    });
                }
            }
        }
    }
    Ok(Delivery {
        expected_tree_hash: None,
        content: plan.content,
    })
}

pub(crate) fn write_files(root: &Path, files: Files) {
    for (path, content) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
}

pub(crate) fn read(path: PathBuf) -> String {
    fs::read_to_string(path).unwrap()
}

/// The hash a folder holding exactly `files` has.
pub(crate) fn hash_of(files: Files) -> TreeHash {
    let dir = tempfile::tempdir().unwrap();
    write_files(dir.path(), files);
    lapis_fs::hash_tree(dir.path()).unwrap().root
}

pub(crate) struct Harness {
    pub dir: tempfile::TempDir,
    pub store: Arc<Store>,
    pub fake: Arc<Fake>,
    pub manager: TransferManager,
    pub lock: EngineLock,
}

impl Harness {
    pub async fn new(plans: Vec<Plan>) -> Self {
        Self::with_slots(2, plans).await
    }

    pub async fn with_slots(slots: usize, plans: Vec<Plan>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open_in_memory().unwrap());
        let lock = EngineLock::acquire(dir.path()).unwrap();
        let fake = Arc::new(Fake {
            store: Arc::clone(&store),
            plans: Mutex::new(plans.into()),
            seen: Mutex::new(Vec::new()),
            dropped: Arc::new(AtomicUsize::new(0)),
        });
        let (manager, _) = open(&store, &fake, slots, &lock).await;
        Self {
            dir,
            store,
            fake,
            manager,
            lock,
        }
    }

    /// A fresh manager over the same store, as after a restart.
    pub async fn restart(&mut self) -> RecoveryReport {
        let (manager, report) = open(&self.store, &self.fake, 2, &self.lock).await;
        self.manager = manager;
        report
    }

    pub fn destination(&self, app_id: u64) -> PathBuf {
        self.dir.path().join("games").join(app_id.to_string())
    }

    pub fn staging(&self, app_id: u64, job: &TransferJob) -> PathBuf {
        crate::paths::staging_dir(&self.destination(app_id), job.id)
    }

    pub fn request(&self, app_id: u64) -> TransferRequest {
        TransferRequest {
            canonical_id: CanonicalId::steam(app_id),
            title: format!("Game {app_id}"),
            source: GameSource::new(GameSourceKind::Depot, "fake", app_id.to_string()),
            driver_key: "fake.depot".to_owned(),
            kind: TransferKind::Depot,
            destination: self.destination(app_id),
            expected_tree_hash: None,
            driver_state: None,
            metadata: GameMetadata::default(),
        }
    }

    pub async fn enqueue(&self, app_id: u64) -> TransferJob {
        self.submit(self.request(app_id)).await
    }

    pub async fn submit(&self, request: TransferRequest) -> TransferJob {
        match self.manager.enqueue(request).await.unwrap() {
            lapis_store::Enqueued::Created(job) => job,
            lapis_store::Enqueued::AlreadyActive(job) => panic!("already active: {}", job.id),
        }
    }

    /// Enqueues and waits for the job to finish.
    pub async fn install(&self, app_id: u64) -> TransferJob {
        let job = self.enqueue(app_id).await;
        self.manager.wait(job.id).await.unwrap()
    }

    pub fn game(&self, app_id: u64) -> Option<GameEntity> {
        self.store
            .game_by_canonical_id(&CanonicalId::steam(app_id))
            .unwrap()
    }

    pub fn state(&self, app_id: u64) -> GameState {
        self.game(app_id).unwrap().state
    }

    pub async fn called(&self, times: usize) {
        until(|| self.fake.calls() >= times).await;
    }
}

async fn open(
    store: &Arc<Store>,
    fake: &Arc<Fake>,
    slots: usize,
    lock: &EngineLock,
) -> (TransferManager, RecoveryReport) {
    let config = TransferConfig {
        max_concurrent: slots,
        progress_save_interval: Duration::from_millis(10),
        event_interval: Duration::from_millis(5),
        cancel_grace: Duration::from_millis(100),
        ..Default::default()
    };
    let provider: Arc<dyn AcquisitionProvider> = fake.clone();
    let providers = Arc::new(StaticProviders::new(vec![provider]));
    TransferManager::open(Arc::clone(store), providers, config, lock)
        .await
        .unwrap()
}

pub(crate) async fn until(mut done: impl FnMut() -> bool) {
    let waiting = async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), waiting)
        .await
        .expect("timed out");
}
