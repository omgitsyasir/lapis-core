use std::sync::Arc;
use std::time::Duration;

use lapis_domain::{ConnectivityMode, ConnectivityState, GameMetadata, sync_interval_key};
use tokio::sync::broadcast;
use tokio::time::Instant;

use super::*;
use crate::sync_backoff::Wait;
use crate::sync_dto::SyncEventState;
use crate::sync_transport::{TransportState, TransportStatus};
use crate::test_support::Bed;
use crate::test_sync::{FakeHub, FakeTransport, Pair};
use crate::{EngineEvent, LapisEngine};

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[tokio::test(start_paused = true)]
async fn the_change_watch_waits_for_quiet_but_not_beyond_the_longest() {
    let mut watch = ChangeWatch::default();
    let t0 = Instant::now();
    watch.observe(5, t0);
    assert!(!watch.due(t0 + secs(3600)), "the first sight is a baseline");
    watch.observe(6, t0 + secs(2));
    assert!(!watch.due(t0 + secs(11)));
    assert!(watch.due(t0 + secs(12)));
    assert!(!watch.due(t0 + secs(13)), "due once");
    // Growth every 5 s never goes quiet, so the longest wait ends it.
    for n in 0..13 {
        watch.observe(10 + n, t0 + secs(20 + 5 * n as u64));
    }
    assert!(!watch.due(t0 + secs(20 + 55)));
    assert!(watch.due(t0 + secs(20 + 60)));
}

/// An engine with the fake instance `hub` registered and the game of [`Pair::GAME`].
struct Rig {
    bed: Bed,
    engine: LapisEngine,
    remote: Arc<FakeTransport>,
    events: broadcast::Receiver<EngineEvent>,
}

impl Rig {
    async fn new(interval_minutes: Option<u32>) -> Self {
        let bed = Bed::new();
        bed.seed(70, |game| game.id = Pair::GAME);
        if let Some(minutes) = interval_minutes {
            bed.store()
                .set_setting(&sync_interval_key(), &minutes)
                .unwrap();
        }
        let (engine, _) = bed.open().await;
        let remote = FakeTransport::new("hub", &Arc::new(FakeHub::default()));
        engine.inner().sync.register(remote.clone());
        let events = engine.subscribe();
        Self {
            bed,
            engine,
            remote,
            events,
        }
    }

    /// Lets time pass in steps, giving the scheduler and its passes room to run.
    async fn run_for(&self, span: Duration) {
        crate::test_remote::run_for(span).await;
    }

    /// The passes that ended in `state` since this was last called.
    fn passes(&mut self, state: SyncEventState) -> usize {
        let mut count = 0;
        while let Ok(event) = self.events.try_recv() {
            if let EngineEvent::SyncStateChanged { state: s, .. } = event
                && s == state
            {
                count += 1;
            }
        }
        count
    }

    /// Passes that ended in `state`, waiting up to `within` of virtual time for the first.
    async fn passes_within(&mut self, state: SyncEventState, within: Duration) -> usize {
        let end = Instant::now() + within;
        let mut count = self.passes(state);
        while count == 0 && Instant::now() < end {
            self.run_for(Duration::from_millis(250)).await;
            count += self.passes(state);
        }
        count
    }

    fn pulls(&self) -> usize {
        self.remote.hub.state().pulls.len()
    }

    async fn edit(&self, text: &str) {
        let metadata = GameMetadata {
            notes: Some(text.to_owned()),
            ..Default::default()
        };
        self.engine
            .set_metadata(Pair::GAME, metadata)
            .await
            .unwrap();
    }

    fn set_status(&self, state: TransportState) {
        *self.remote.status.lock().unwrap() = TransportStatus { state, code: None };
    }
}

#[tokio::test(start_paused = true)]
async fn a_change_is_synced_10_s_after_it_goes_quiet() {
    let rig = Rig::new(None).await;
    rig.run_for(secs(5)).await;
    assert_eq!(rig.pulls(), 0, "nothing changed, nothing to do");
    rig.edit("one").await;
    rig.run_for(secs(8)).await;
    assert_eq!(rig.pulls(), 0, "still inside the quiet time");
    rig.run_for(secs(6)).await;
    assert_eq!(rig.pulls(), 1);
    assert!(rig.remote.hub.state().received > 0);
    // The pass wrote this device's last sync time, which is one more change to pass on.
    rig.run_for(secs(30)).await;
    let settled = rig.pulls();
    assert!(settled <= 2);
    rig.run_for(secs(120)).await;
    assert_eq!(rig.pulls(), settled, "no change, no pass");
    rig.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn continuous_changes_are_synced_within_60_s_of_the_first() {
    let rig = Rig::new(None).await;
    rig.run_for(secs(3)).await;
    for n in 0..11 {
        rig.edit(&format!("edit {n}")).await;
        rig.run_for(secs(5)).await;
    }
    assert_eq!(rig.pulls(), 0, "55 s in: the quiet time never came");
    for n in 11..16 {
        rig.edit(&format!("edit {n}")).await;
        rig.run_for(secs(2)).await;
    }
    assert!(rig.pulls() >= 1, "65 s in: the longest wait is over");
    rig.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn the_interval_setting_sets_the_periodic_pass() {
    let mut rig = Rig::new(Some(1)).await;
    rig.run_for(secs(50)).await;
    assert_eq!(rig.passes(SyncEventState::Synced), 0);
    rig.run_for(secs(15)).await;
    assert!(rig.passes(SyncEventState::Synced) >= 1);
    // What that pass changed is passed on; then it is quiet until the next minute.
    rig.run_for(secs(40)).await;
    rig.passes(SyncEventState::Synced);
    rig.run_for(secs(10)).await;
    assert_eq!(rig.passes(SyncEventState::Synced), 0);
    rig.run_for(secs(20)).await;
    assert!(
        rig.passes(SyncEventState::Synced) >= 1,
        "a minute after the last"
    );
    rig.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_burst_of_remote_changes_makes_one_pass_within_2_s() {
    let mut rig = Rig::new(None).await;
    rig.run_for(secs(2)).await;
    let schedule = &rig.engine.inner().sync.schedule;
    for _ in 0..10 {
        schedule.request("hub");
    }
    // 1 s to coalesce and a tick of 0.5 s, then the pass itself.
    assert_eq!(rig.passes_within(SyncEventState::Synced, secs(3)).await, 1);
    assert_eq!(rig.pulls(), 1);
    rig.run_for(secs(5)).await;
    assert_eq!(rig.pulls(), 1);
    rig.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn an_offline_instance_is_retried_after_30_s_then_60_s_then_120_s() {
    let mut rig = Rig::new(None).await;
    rig.set_status(TransportState::Offline);
    rig.engine.sync_now(None).await.unwrap();
    assert_eq!(rig.passes(SyncEventState::Offline), 1);
    rig.run_for(secs(28)).await;
    assert_eq!(rig.passes(SyncEventState::Offline), 0);
    rig.run_for(secs(4)).await;
    assert_eq!(rig.passes(SyncEventState::Offline), 1, "30 s");
    rig.run_for(secs(56)).await;
    assert_eq!(rig.passes(SyncEventState::Offline), 0);
    rig.run_for(secs(6)).await;
    assert_eq!(rig.passes(SyncEventState::Offline), 1, "60 s later");
    rig.run_for(secs(110)).await;
    assert_eq!(rig.passes(SyncEventState::Offline), 0);
    rig.run_for(secs(10)).await;
    assert_eq!(rig.passes(SyncEventState::Offline), 1, "120 s later");
    // Back online, the next retry works and the schedule is forgotten.
    rig.set_status(TransportState::Ok);
    rig.run_for(secs(250)).await;
    assert!(rig.passes(SyncEventState::Synced) >= 1);
    assert_eq!(rig.engine.inner().sync.backoff.wait_of("hub"), Wait::None);
    rig.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn an_instance_that_needs_the_user_is_left_alone_until_something_changes() {
    let mut rig = Rig::new(Some(1)).await;
    rig.set_status(TransportState::AuthRequired);
    rig.engine.sync_now(None).await.unwrap();
    assert_eq!(rig.passes(SyncEventState::AuthRequired), 1);
    rig.edit("changed meanwhile").await;
    rig.run_for(secs(600)).await;
    assert_eq!(rig.passes(SyncEventState::AuthRequired), 0);
    assert_eq!(rig.pulls(), 0);

    // The sidecar says the sign-in is done.
    rig.set_status(TransportState::Ok);
    rig.engine.inner().sync.status_changed("hub", true);
    assert_eq!(rig.passes_within(SyncEventState::Synced, secs(3)).await, 1);
    rig.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn sync_now_runs_a_waiting_instance_and_a_change_of_datasets_wakes_it() {
    let mut rig = Rig::new(None).await;
    rig.set_status(TransportState::Locked);
    rig.engine.sync_now(None).await.unwrap();
    rig.set_status(TransportState::Ok);
    assert!(
        rig.engine
            .inner()
            .sync
            .backoff
            .blocks("hub", Instant::now())
    );
    rig.engine.sync_now(Some("hub")).await.unwrap();
    assert_eq!(rig.passes(SyncEventState::Synced), 1);
    assert!(
        !rig.engine
            .inner()
            .sync
            .backoff
            .blocks("hub", Instant::now())
    );
    rig.set_status(TransportState::Error);
    rig.engine.sync_now(None).await.unwrap();
    rig.set_status(TransportState::Ok);
    rig.engine.inner().sync.wake("hub");
    assert_eq!(rig.passes_within(SyncEventState::Synced, secs(3)).await, 1);
    rig.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn coming_back_online_retries_at_once() {
    let mut rig = Rig::new(None).await;
    let offline = ConnectivityState {
        mode: ConnectivityMode::ServerOffline,
        server_key: None,
        peer_count: 0,
    };
    rig.engine.set_connectivity(offline).await.unwrap();
    rig.set_status(TransportState::Offline);
    rig.engine.sync_now(None).await.unwrap();
    rig.set_status(TransportState::Ok);
    rig.run_for(secs(5)).await;
    rig.passes(SyncEventState::Offline);
    assert_eq!(rig.passes(SyncEventState::Synced), 0, "waiting for 30 s");
    rig.engine
        .set_connectivity(ConnectivityState::default())
        .await
        .unwrap();
    assert_eq!(rig.passes_within(SyncEventState::Synced, secs(2)).await, 1);
    rig.engine.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn nothing_runs_after_shutdown() {
    let rig = Rig::new(Some(1)).await;
    rig.engine.shutdown().await;
    rig.run_for(secs(300)).await;
    assert_eq!(rig.pulls(), 0);
    drop(rig.bed);
}
