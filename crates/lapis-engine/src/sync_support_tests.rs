//! Two engines and an in-process hub they sync through, standing in for a remote instance.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use lapis_domain::Dataset;
use serde_json::Value;
use uuid::Uuid;

use crate::sync_transport::{
    BLOB_UNAVAILABLE, ProgressFn, PulledPage, SyncTransport, TransportError, TransportFuture,
    TransportStatus,
};
use crate::test_support::Bed;
use crate::{GameEntity, LapisEngine};

/// What the instance holds: ops in the order they arrived and blobs by hash.
#[derive(Debug, Default)]
pub(crate) struct HubState {
    pub ops: Vec<Value>,
    op_ids: HashSet<String>,
    batches: HashSet<Uuid>,
    pub blobs: HashMap<String, Vec<u8>>,
    /// Every cursor a pull was asked from, in order.
    pub pulls: Vec<Option<String>>,
    /// Ops received in accepted batches, counting repeats.
    pub received: usize,
}

#[derive(Debug, Default)]
pub(crate) struct FakeHub(pub Mutex<HubState>);

impl FakeHub {
    pub(crate) fn state(&self) -> std::sync::MutexGuard<'_, HubState> {
        self.0.lock().unwrap()
    }
}

/// Which call a scripted failure is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Call {
    Pull,
    Push,
    GetBlob,
}

#[derive(Debug)]
pub(crate) struct FakeTransport {
    remote_id: String,
    pub hub: Arc<FakeHub>,
    pub status: Mutex<TransportStatus>,
    /// Fails the next call of that kind, once.
    pub fail_next: Mutex<Option<(Call, usize, TransportError)>>,
    /// The most ops a page holds; pages are cut short to exercise cursors.
    pub page: Mutex<usize>,
    /// Blobs asked for through `get_blob`.
    pub fetched: Mutex<Vec<String>>,
    /// The `(deviceId, opId)` of every op this instance pushed.
    pub sent: Mutex<Vec<(String, String)>>,
}

impl FakeTransport {
    pub(crate) fn new(remote_id: &str, hub: &Arc<FakeHub>) -> Arc<Self> {
        Arc::new(Self {
            remote_id: remote_id.to_owned(),
            hub: Arc::clone(hub),
            status: Mutex::new(TransportStatus::ok()),
            fail_next: Mutex::default(),
            page: Mutex::new(usize::MAX),
            fetched: Mutex::default(),
            sent: Mutex::default(),
        })
    }

    pub(crate) fn fail(&self, call: Call, code: &str, retryable: bool) {
        self.fail_after(call, 0, code, retryable);
    }

    /// Fails the call of that kind after `skip` of them went through.
    pub(crate) fn fail_after(&self, call: Call, skip: usize, code: &str, retryable: bool) {
        let error = TransportError {
            code: code.to_owned(),
            message: format!("{code} was scripted"),
            retryable,
        };
        *self.fail_next.lock().unwrap() = Some((call, skip, error));
    }

    fn scripted(&self, call: Call) -> Result<(), TransportError> {
        let mut next = self.fail_next.lock().unwrap();
        match next.take() {
            Some((wanted, 0, error)) if wanted == call => Err(error),
            Some((wanted, skip, error)) if wanted == call => {
                *next = Some((wanted, skip - 1, error));
                Ok(())
            }
            other => {
                *next = other;
                Ok(())
            }
        }
    }
}

fn ready<T: Send + 'static>(done: Result<T, TransportError>) -> TransportFuture<'static, T> {
    Box::pin(async move { done })
}

impl SyncTransport for FakeTransport {
    fn remote_id(&self) -> &str {
        &self.remote_id
    }

    fn name(&self) -> &str {
        "Test bucket"
    }

    fn datasets(&self) -> Vec<Dataset> {
        Dataset::SELECTABLE.to_vec()
    }

    fn status(&self) -> TransportFuture<'_, TransportStatus> {
        ready(Ok(self.status.lock().unwrap().clone()))
    }

    fn pull(&self, cursor: Option<String>, limit: u32) -> TransportFuture<'_, PulledPage> {
        let mut hub = self.hub.state();
        hub.pulls.push(cursor.clone());
        if let Err(error) = self.scripted(Call::Pull) {
            return ready(Err(error));
        }
        let from: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
        let size = (limit as usize).min(*self.page.lock().unwrap());
        let to = hub.ops.len().min(from + size);
        let ops = hub.ops[from..to].to_vec();
        let more = to < hub.ops.len();
        ready(Ok(PulledPage {
            ops,
            cursor: to.to_string(),
            more,
        }))
    }

    fn push(&self, batch_id: Uuid, ops: Vec<Value>) -> TransportFuture<'_, ()> {
        if let Err(error) = self.scripted(Call::Push) {
            return ready(Err(error));
        }
        let mut sent = self.sent.lock().unwrap();
        for op in &ops {
            let text = |key: &str| op[key].as_str().unwrap_or_default().to_owned();
            sent.push((text("deviceId"), text("opId")));
        }
        let mut hub = self.hub.state();
        if hub.batches.insert(batch_id) {
            hub.received += ops.len();
            for op in ops {
                let id = op["opId"].as_str().unwrap_or_default().to_owned();
                if hub.op_ids.insert(id) {
                    hub.ops.push(op);
                }
            }
        }
        ready(Ok(()))
    }

    fn has_blobs(&self, hashes: Vec<String>) -> TransportFuture<'_, BTreeSet<String>> {
        let hub = self.hub.state();
        let held = hashes.into_iter().filter(|h| hub.blobs.contains_key(h));
        ready(Ok(held.collect()))
    }

    fn put_blob(&self, hash: String, _size: u64, path: PathBuf) -> TransportFuture<'_, ()> {
        let bytes = fs::read(path).unwrap();
        self.hub.state().blobs.insert(hash, bytes);
        ready(Ok(()))
    }

    fn get_blob(
        &self,
        hash: String,
        dest: PathBuf,
        _progress: ProgressFn,
    ) -> TransportFuture<'_, ()> {
        self.fetched.lock().unwrap().push(hash.clone());
        if let Err(error) = self.scripted(Call::GetBlob) {
            return ready(Err(error));
        }
        let bytes = self.hub.state().blobs.get(&hash).cloned();
        let Some(bytes) = bytes else {
            let unavailable = TransportError {
                code: BLOB_UNAVAILABLE.to_owned(),
                message: "not here yet".to_owned(),
                retryable: true,
            };
            return ready(Err(unavailable));
        };
        fs::write(dest, bytes).unwrap();
        ready(Ok(()))
    }
}

/// Two devices of one library that share a hub, each with the game `GAME` installed.
pub(crate) struct Pair {
    pub a_bed: Bed,
    pub b_bed: Bed,
    pub a: LapisEngine,
    pub b: LapisEngine,
    pub a_id: String,
    pub b_id: String,
    pub hub: Arc<FakeHub>,
    pub a_remote: Arc<FakeTransport>,
    pub b_remote: Arc<FakeTransport>,
}

impl Pair {
    pub(crate) const GAME: Uuid = Uuid::from_u128(0x70);

    /// Both beds hold game 70 under the id [`GAME`](Self::GAME), unless `seeded` is false.
    pub(crate) async fn new(seeded: bool) -> Self {
        let (a_bed, b_bed) = (Bed::new(), Bed::new());
        for bed in [&a_bed, &b_bed] {
            if seeded {
                bed.seed(70, |game: &mut GameEntity| game.id = Self::GAME);
            }
        }
        let (a, a_report) = a_bed.open().await;
        let (b, b_report) = b_bed.open().await;
        let hub = Arc::new(FakeHub::default());
        let a_remote = FakeTransport::new("hub", &hub);
        let b_remote = FakeTransport::new("hub", &hub);
        a.inner().sync.register(a_remote.clone());
        b.inner().sync.register(b_remote.clone());
        Self {
            a_bed,
            b_bed,
            a,
            b,
            a_id: a_report.device_id,
            b_id: b_report.device_id,
            hub,
            a_remote,
            b_remote,
        }
    }

    /// A, then B, then A again: whatever either wrote reaches the other.
    pub(crate) async fn settle(&self) {
        for engine in [&self.a, &self.b, &self.a] {
            engine.sync_now(None).await.unwrap();
        }
    }

    pub(crate) async fn shutdown(&self) {
        self.a.shutdown().await;
        self.b.shutdown().await;
    }
}
