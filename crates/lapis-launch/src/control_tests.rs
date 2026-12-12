use std::fmt::Debug;
use std::time::Duration;

use chrono::Utc;
use lapis_domain::{GameState, Os};

use super::*;
use crate::test_support::{Behavior, Fixture, wait_until};
use crate::{ExitSummary, LaunchRequest};

/// A claimed game with an open session on this test process, as an earlier engine leaves.
fn earlier_run(f: &Fixture) -> Uuid {
    f.store.claim_running(f.game).unwrap();
    let session = f.store.start_session(f.game, "pc", Utc::now()).unwrap();
    let pid = std::process::id();
    f.store
        .set_session_process(session.id, pid, liveness::start_mark(pid))
        .unwrap();
    session.id
}

fn assert_not_running(result: Result<()>) {
    assert!(
        matches!(result, Err(LaunchError::NotRunning(_))),
        "{result:?}"
    );
}

fn refused<T: Debug>(result: Result<T>) {
    assert!(
        matches!(result, Err(LaunchError::ShuttingDown)),
        "{result:?}"
    );
}

#[tokio::test]
async fn stop_kills_a_supervised_game_and_events_report_the_run() {
    let f = Fixture::new();
    let launcher = f.launcher().await;
    let mut events = launcher.subscribe();
    assert_not_running(launcher.stop(f.game).await);

    let handle = launcher.launch(f.request()).await.unwrap();
    let session_id = handle.session_id;
    launcher.stop(f.game).await.unwrap();

    assert_eq!(f.runner.killed_trees(), [std::process::id()]);
    assert_eq!(f.state(), GameState::Running);
    f.runner.exit(1);
    let summary = handle.wait().await;
    assert_eq!(
        events.try_recv().unwrap(),
        LaunchEvent::Started {
            game_id: f.game,
            session_id,
            pid: Some(std::process::id()),
        }
    );
    assert_eq!(
        events.try_recv().unwrap(),
        LaunchEvent::Exited {
            game_id: f.game,
            summary,
        }
    );
    assert_not_running(launcher.stop(f.game).await);
}

#[tokio::test]
async fn stop_refuses_a_game_that_has_no_process_yet() {
    let f = Fixture::new();
    f.edit(|g| g.scripts.pre_launch = f.hook("pre"));
    f.runner.set("pre", Behavior::Hang);
    let launcher = f.launcher().await;

    let (starting, request) = (launcher.clone(), f.request());
    let launch = tokio::spawn(async move { starting.launch(request).await });
    wait_until(|| !f.runner.specs().is_empty()).await;

    let result = launcher.stop(f.game).await;
    assert!(
        matches!(result, Err(LaunchError::StillStarting(_))),
        "{result:?}"
    );
    assert!(f.runner.killed_trees().is_empty());
    assert!(launch.await.unwrap().is_err());
    assert_not_running(launcher.stop(f.game).await);
}

#[tokio::test]
async fn stop_reaches_an_earlier_run_but_never_a_reused_pid() {
    let f = Fixture::new();
    let session = earlier_run(&f);
    let launcher = f.launcher().await;

    launcher.stop(f.game).await.unwrap();
    assert_eq!(f.runner.killed_trees(), [std::process::id()]);

    let pid = std::process::id();
    let other = liveness::start_mark(pid).map(|mark| mark - 1000);
    f.store.set_session_process(session, pid, other).unwrap();
    assert_not_running(launcher.stop(f.game).await);
    assert_eq!(f.runner.killed_trees().len(), 1);
}

#[tokio::test]
async fn stop_never_kills_an_earlier_run_without_a_start_mark() {
    let f = Fixture::new();
    let session = earlier_run(&f);
    let pid = std::process::id();
    f.store.set_session_process(session, pid, None).unwrap();
    let launcher = f.launcher().await;

    assert_not_running(launcher.stop(f.game).await);
    assert!(f.runner.killed_trees().is_empty());
}

#[tokio::test]
async fn shutdown_leaves_a_running_game_as_it_is() {
    let f = Fixture::new();
    f.edit(|g| g.scripts.post_exit = f.hook("post"));
    let launcher = f.launcher().await;
    let mut events = launcher.subscribe();
    let handle = launcher.launch(f.request()).await.unwrap();

    launcher.clone().shutdown().await;
    launcher.shutdown().await;

    let detached = ExitSummary {
        detached: true,
        ..Default::default()
    };
    assert_eq!(handle.wait().await, detached);
    assert!(f.runner.killed().is_empty() && f.runner.killed_trees().is_empty());
    assert_eq!(f.runner.started(), ["game.exe"]);
    assert_eq!(f.state(), GameState::Running);
    assert_eq!(f.read("game/video.ini"), "tv video");
    assert_eq!(f.store.list_open_sessions().unwrap().len(), 1);
    assert!(matches!(events.try_recv(), Ok(LaunchEvent::Started { .. })));
    assert!(events.try_recv().is_err());

    refused(launcher.stop(f.game).await);
    let failure = launcher.launch(f.request()).await.unwrap_err();
    assert!(
        matches!(failure.error, LaunchError::ShuttingDown),
        "{failure}"
    );
    refused(launcher.snapshot_saves(f.request()).await);
    refused(launcher.restore_saves(LaunchRequest::default(), "x").await);

    let (_reopened, report) = f.open_on(Os::Windows).await;
    assert_eq!(report.still_running, [f.game]);
}

#[tokio::test]
async fn shutdown_finishes_the_clean_up_of_a_game_that_exited() {
    let f = Fixture::new();
    f.edit(|g| g.scripts.post_launch = f.hook("helper"));
    // Still running when the game exits and the shutdown comes.
    f.runner.set("helper", Behavior::Hang);
    let launcher = f.launcher().await;
    let handle = launcher.launch(f.request()).await.unwrap();
    wait_until(|| f.runner.started().len() == 2).await;
    f.runner.exit(0);

    launcher.shutdown().await;

    assert_eq!(f.state(), GameState::Installed);
    assert_eq!(f.read("game/video.ini"), "host video");
    assert!(f.store.list_open_sessions().unwrap().is_empty());
    let summary = handle.wait().await;
    assert!(!summary.detached);
    assert_eq!(summary.exit_code, Some(0));
}

#[tokio::test]
async fn shutdown_waits_for_a_launch_in_progress_and_refuses_others() {
    let f = Fixture::new();
    f.edit(|g| g.scripts.pre_launch = f.hook("pre"));
    f.runner.set("pre", Behavior::Hang);
    let launcher = f.launcher().await;
    let (starting, request) = (launcher.clone(), f.request());
    let launch = tokio::spawn(async move { starting.launch(request).await });
    wait_until(|| !f.runner.specs().is_empty()).await;

    // Begun, and still waiting for the launch.
    let begun = tokio::time::timeout(Duration::ZERO, launcher.shutdown()).await;
    assert!(begun.is_err());
    refused(launcher.snapshot_saves(f.request()).await);
    assert!(launcher.launch(f.request()).await.is_err());

    launcher.shutdown().await;

    // The script timed out and the launch undid itself before shutdown returned.
    assert_eq!(f.state(), GameState::Installed);
    assert!(launch.await.unwrap().is_err());
}
