//! The post-exit hook and the companion's deadlines. Real time, with margins: each test
//! compares moments that are several times further apart than a loaded machine's jitter.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_domain::Os;
use tokio::time::{Instant, sleep};

use super::*;
use crate::companion::tests::{Bed, Plays, open_tuned, source};
use crate::test_support::{Fixture, wait_until};

#[derive(Debug)]
struct Hook {
    delay: Duration,
    calls: Mutex<Vec<Uuid>>,
    done: AtomicBool,
}

impl Hook {
    fn new(delay: Duration) -> Arc<Self> {
        Arc::new(Self {
            delay,
            calls: Mutex::default(),
            done: AtomicBool::new(false),
        })
    }

    fn finished(&self) -> bool {
        self.done.load(Ordering::SeqCst)
    }
}

#[derive(Debug)]
struct Shared(Arc<Hook>);

impl PostExitSync for Shared {
    fn after_exit(&self, game_id: Uuid) -> PostExitFuture {
        let hook = Arc::clone(&self.0);
        Box::pin(async move {
            hook.calls.lock().unwrap().push(game_id);
            sleep(hook.delay).await;
            hook.done.store(true, Ordering::SeqCst);
        })
    }
}

async fn bed(hook: &Arc<Hook>, sync_cap: u64, grace: u64, companion_cap: u64) -> Bed {
    let f = Fixture::new();
    let source = source(&f);
    let hook = Arc::clone(hook);
    open_tuned(f, Plays::Stays, source, Os::Windows, move |config| {
        config.post_exit_sync = Some(Arc::new(Shared(hook)));
        config.post_exit_sync_cap = Duration::from_millis(sync_cap);
        config.companion_grace = Duration::from_millis(grace);
        config.companion_cap = Duration::from_millis(companion_cap);
    })
    .await
}

/// Runs the game to its exit and returns when the clean-up is over.
async fn run(bed: &Bed) -> Instant {
    let handle = bed.launcher.launch(bed.f.request()).await.unwrap();
    bed.started().await;
    bed.f.runner.exit(0);
    handle.wait().await;
    Instant::now()
}

#[tokio::test]
async fn the_clean_up_waits_for_a_sync_that_is_quick_enough() {
    let hook = Hook::new(Duration::from_millis(200));
    let bed = bed(&hook, 5_000, 60_000, 60_000).await;
    let id = bed.f.entity().id;

    let before = Instant::now();
    run(&bed).await;

    assert!(hook.finished());
    assert!(before.elapsed() >= Duration::from_millis(200));
    assert_eq!(*hook.calls.lock().unwrap(), [id]);
    bed.launcher.shutdown().await;
}

#[tokio::test]
async fn a_sync_past_the_cap_goes_on_alone() {
    let hook = Hook::new(Duration::from_millis(1_200));
    let bed = bed(&hook, 150, 60_000, 60_000).await;

    let before = Instant::now();
    run(&bed).await;
    let waited = before.elapsed();

    assert!(!hook.finished());
    assert!(waited < Duration::from_millis(1_000), "{waited:?}");
    wait_until(|| hook.finished()).await;
    bed.launcher.shutdown().await;
}

#[tokio::test]
async fn the_companion_has_its_grace_from_the_end_of_the_clean_up() {
    let hook = Hook::new(Duration::from_millis(300));
    let bed = bed(&hook, 5_000, 400, 60_000).await;

    let over = run(&bed).await;

    // The game exited 300 ms ago or more; a grace from the exit would be 100 ms from over.
    assert!(hook.finished());
    assert_eq!(bed.reaped(), 0);
    wait_until(|| bed.reaped() == 1).await;
    assert!(
        over.elapsed() >= Duration::from_millis(300),
        "{:?}",
        over.elapsed()
    );
    bed.launcher.shutdown().await;
}

#[tokio::test]
async fn the_companion_never_outlives_the_cap_after_the_exit() {
    let hook = Hook::new(Duration::from_millis(1_500));
    let bed = bed(&hook, 5_000, 60_000, 300).await;
    let handle = bed.launcher.launch(bed.f.request()).await.unwrap();
    bed.started().await;

    bed.f.runner.exit(0);
    let exited = Instant::now();
    wait_until(|| bed.reaped() == 1).await;

    // Killed on the cap, while the clean-up still waits for the sync.
    assert!(
        exited.elapsed() >= Duration::from_millis(250),
        "{:?}",
        exited.elapsed()
    );
    assert!(
        exited.elapsed() < Duration::from_millis(1_200),
        "{:?}",
        exited.elapsed()
    );
    assert!(!hook.finished());
    handle.wait().await;
    bed.launcher.shutdown().await;
}

#[tokio::test]
async fn without_a_hook_the_grace_runs_from_the_exit_as_before() {
    let f = Fixture::new();
    let source = source(&f);
    let bed = open_tuned(f, Plays::Stays, source, Os::Windows, |config| {
        config.companion_grace = Duration::from_millis(100);
        config.companion_cap = Duration::from_millis(60_000);
    })
    .await;

    run(&bed).await;

    wait_until(|| bed.reaped() == 1).await;
    bed.launcher.shutdown().await;
}
