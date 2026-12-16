//! The launcher around a fake runner that only records what it was asked to freeze.

use std::time::Duration;

use chrono::Utc;
use lapis_domain::{GameState, MultiplayerMode, ProtectionInfo};

use super::support::*;
use super::*;
use crate::test_support::{Behavior, Fixture, wait_until};

#[tokio::test]
async fn suspend_and_resume_change_the_game_once_each() {
    let f = Fixture::new();
    let mut run = running(&f).await;
    let game_id = f.game;
    run.launcher.resume(game_id).await.unwrap();
    assert_eq!(run.runner.resumptions(), 0);

    run.launcher.suspend(game_id).await.unwrap();
    run.launcher.suspend(game_id).await.unwrap();

    assert_eq!(f.state(), GameState::Suspended);
    assert_eq!(
        *run.runner.journaled.lock().unwrap(),
        [Some(vec![own_mark()])]
    );
    assert_eq!(journal(&f), Some(vec![own_mark()]));
    let refused = run.launcher.snapshot_saves(f.request()).await;
    assert!(
        matches!(refused, Err(LaunchError::AlreadyRunning(_))),
        "{refused:?}"
    );
    assert!(run.launcher.launch(f.request()).await.is_err());

    run.launcher.resume(game_id).await.unwrap();
    run.launcher.resume(game_id).await.unwrap();

    assert_eq!(f.state(), GameState::Running);
    assert_eq!(*run.runner.resumed.lock().unwrap(), [vec![own_mark()]]);
    assert_eq!(journal(&f), None);
    assert_eq!(
        drain(&mut run.events),
        [
            LaunchEvent::Suspended { game_id },
            LaunchEvent::Resumed { game_id }
        ]
    );
    f.runner.exit(0);
    run.handle.wait().await;
    for result in [
        run.launcher.suspend(game_id).await,
        run.launcher.resume(game_id).await,
    ] {
        assert!(
            matches!(result, Err(LaunchError::NotRunning(_))),
            "{result:?}"
        );
    }
}

#[tokio::test]
async fn anti_cheat_and_online_only_games_are_never_signalled() {
    let online = |f: &Fixture| {
        f.edit(|g| {
            g.metadata.multiplayer_modes = vec![MultiplayerMode {
                mode: "Online".to_owned(),
                protocol: None,
                min_players: 2,
                max_players: 4,
                spectators: 0,
                description: None,
            }];
        });
    };
    let listed = |f: &Fixture| {
        f.edit(|g| {
            g.metadata.protection = ProtectionInfo {
                anti_cheat: vec!["Vanguard".to_owned()],
                ..Default::default()
            };
        });
    };
    let installed = |f: &Fixture| f.put("game/EasyAntiCheat/settings.json", "{}");
    for protect in [&online as &dyn Fn(&Fixture), &listed, &installed] {
        let f = Fixture::new();
        protect(&f);
        let mut run = running(&f).await;

        let result = run.launcher.suspend(f.game).await;

        assert!(
            matches!(result, Err(LaunchError::SuspendUnsupported { .. })),
            "{result:?}"
        );
        assert_eq!(run.runner.suspensions(), 0);
        assert_eq!(journal(&f), None);
        assert_eq!(f.state(), GameState::Running);
        assert!(drain(&mut run.events).is_empty());
    }
}

#[tokio::test]
async fn a_runner_that_cannot_freeze_refuses() {
    let f = Fixture::new();
    let launcher = f.launcher().await;
    let _handle = launcher.launch(f.request()).await.unwrap();

    let result = launcher.suspend(f.game).await;

    assert!(
        matches!(result, Err(LaunchError::SuspendUnsupported { .. })),
        "{result:?}"
    );
    assert_eq!(journal(&f), None);
    assert_eq!(f.state(), GameState::Running);
}

#[tokio::test]
async fn a_failed_freeze_keeps_the_journal_only_while_something_is_frozen() {
    for (fail, kept) in [(Fail::Suspend, false), (Fail::Rollback, true)] {
        let f = Fixture::new();
        let run = running(&f).await;
        run.runner.fail(fail);

        let result = run.launcher.suspend(f.game).await;

        assert!(
            matches!(result, Err(LaunchError::SuspendFailed { .. })),
            "{result:?}"
        );
        assert_eq!(f.state(), GameState::Running);
        assert_eq!(journal(&f).is_some(), kept, "{fail:?}");
        // What was left frozen is thawed by a resume.
        run.runner.fail(Fail::Nothing);
        run.launcher.resume(f.game).await.unwrap();
        assert_eq!(run.runner.resumptions(), usize::from(kept));
        assert_eq!(journal(&f), None);
    }
}

#[tokio::test]
async fn a_game_still_starting_cannot_be_suspended() {
    let f = Fixture::new();
    f.edit(|g| g.scripts.pre_launch = f.hook("pre"));
    f.runner.set("pre", Behavior::Hang);
    let runner = freezer(&f);
    let (launcher, _) = open(&f, &runner).await;
    let (starting, request) = (launcher.clone(), f.request());
    let launch = tokio::spawn(async move { starting.launch(request).await });
    wait_until(|| !f.runner.specs().is_empty()).await;

    let result = launcher.suspend(f.game).await;

    assert!(
        matches!(result, Err(LaunchError::StillStarting(_))),
        "{result:?}"
    );
    assert_eq!(runner.suspensions(), 0);
    assert!(launch.await.unwrap().is_err());
}

#[tokio::test]
async fn a_suspended_game_can_be_stopped() {
    let f = Fixture::new();
    let run = running(&f).await;
    run.launcher.suspend(f.game).await.unwrap();

    run.launcher.stop(f.game).await.unwrap();

    assert_eq!(f.runner.killed_trees(), [std::process::id()]);
    assert_eq!(run.runner.resumptions(), 0);
    assert_eq!(f.state(), GameState::Suspended);
    f.runner.exit(1);
    run.handle.wait().await;
    assert_eq!(f.state(), GameState::Installed);
}

#[tokio::test]
async fn a_game_that_exits_while_suspended_is_thawed_and_cleaned_up() {
    for fail in [Fail::Nothing, Fail::Resume] {
        let f = Fixture::new();
        let mut run = running(&f).await;
        run.launcher.suspend(f.game).await.unwrap();
        run.runner.fail(fail);

        f.runner.exit(0);
        let summary = run.handle.wait().await;

        let resumed = fail == Fail::Nothing;
        assert_eq!(run.runner.resumptions(), usize::from(resumed));
        assert_eq!(journal(&f).is_none(), resumed);
        assert_eq!(summary.errors.is_empty(), resumed, "{summary:?}");
        assert_eq!(f.state(), GameState::Installed);
        assert_eq!(f.read("game/video.ini"), "host video");
        assert!(f.store.list_open_sessions().unwrap().is_empty());
        let events = drain(&mut run.events);
        assert!(
            matches!(
                events.as_slice(),
                [LaunchEvent::Suspended { .. }, LaunchEvent::Exited { .. }]
            ),
            "{events:?}"
        );
    }
}

#[tokio::test]
async fn suspended_time_is_not_played_time() {
    let f = Fixture::new();
    let run = running(&f).await;
    run.launcher.suspend(f.game).await.unwrap();
    tokio::time::sleep(Duration::from_millis(2200)).await;
    run.launcher.resume(f.game).await.unwrap();

    f.runner.exit(0);
    let summary = run.handle.wait().await;

    assert!(summary.played_seconds < 2, "{summary:?}");
    let playtime = f.entity().playtime;
    assert_eq!(playtime.total_seconds(), summary.played_seconds);
    assert_eq!(playtime.session_count(), 1);
}

#[tokio::test]
async fn shutdown_resumes_a_suspended_game() {
    let f = Fixture::new();
    let mut run = running(&f).await;
    let game_id = f.game;
    run.launcher.suspend(game_id).await.unwrap();

    run.launcher.shutdown().await;

    assert_eq!(run.runner.resumptions(), 1);
    assert_eq!(f.state(), GameState::Running);
    assert_eq!(journal(&f), None);
    assert_eq!(
        drain(&mut run.events),
        [
            LaunchEvent::Suspended { game_id },
            LaunchEvent::Resumed { game_id }
        ]
    );
    let refused = run.launcher.resume(game_id).await;
    assert!(
        matches!(refused, Err(LaunchError::ShuttingDown)),
        "{refused:?}"
    );
}

/// What an engine that crashed with `process` suspended leaves behind.
fn crashed(f: &Fixture, process: ProcessMark) {
    f.store.claim_running(f.game).unwrap();
    let session = f.store.start_session(f.game, "pc", Utc::now()).unwrap();
    f.store
        .set_session_process(session.id, process.pid, Some(process.mark))
        .unwrap();
    f.store
        .set_setting(&journal_key(f.game), &vec![process])
        .unwrap();
    assert!(f.store.suspend_running(f.game, Utc::now()).unwrap());
}

#[tokio::test]
async fn recovery_resumes_what_a_crash_left_suspended() {
    let dead = ProcessMark {
        pid: u32::MAX - 7,
        mark: 1,
    };
    for (process, alive) in [(own_mark(), true), (dead, false)] {
        let f = Fixture::new();
        crashed(&f, process);
        let runner = freezer(&f);

        let (_launcher, report) = open(&f, &runner).await;

        assert_eq!(*runner.resumed.lock().unwrap(), [vec![process]]);
        assert_eq!(report.resumed, [f.game]);
        assert!(report.failed.is_empty(), "{report:?}");
        assert_eq!(journal(&f), None);
        let state = if alive {
            GameState::Running
        } else {
            GameState::Installed
        };
        assert_eq!(f.state(), state);
        assert_eq!(report.still_running.contains(&f.game), alive);
    }
}

#[tokio::test]
async fn a_live_game_that_cannot_be_resumed_stays_suspended() {
    let f = Fixture::new();
    crashed(&f, own_mark());
    let runner = freezer(&f);
    runner.fail(Fail::Resume);

    let (launcher, report) = open(&f, &runner).await;

    assert!(report.resumed.is_empty());
    assert_eq!(report.failed.len(), 1);
    assert_eq!(f.state(), GameState::Suspended);
    assert!(journal(&f).is_some());
    runner.fail(Fail::Nothing);
    launcher.resume(f.game).await.unwrap();
    assert_eq!(f.state(), GameState::Running);
    assert_eq!(journal(&f), None);
}
