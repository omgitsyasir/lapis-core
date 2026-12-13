use lapis_domain::{CanonicalId, DlcEntry, GameState, ScriptHook};

use super::*;
use crate::test_support::{Bed, Builtin, request, until};
use crate::{ConflictReason, EngineEvent, LapisEngine};

fn moved_to(state: GameState) -> impl Fn(&EngineEvent) -> bool {
    move |event| matches!(event, EngineEvent::GameStateChanged { state: Some(s), .. } if *s == state)
}

#[tokio::test]
async fn a_launch_and_its_exit_are_reported() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();

    let started = engine.launch(request(id)).await.unwrap();
    assert_eq!(started.pid, Some(std::process::id()));
    assert_eq!(bed.read("games/70/video.ini"), "tv video");
    let seen = until(&mut events, moved_to(GameState::Running)).await;
    assert!(seen.contains(&EngineEvent::GameStarted {
        game_id: id,
        session_id: started.session_id,
        pid: started.pid,
    }));
    let twice = engine.launch(request(id)).await.unwrap_err();
    assert_eq!(twice.code, "game.running");

    bed.runner.exit(3);
    let seen = until(&mut events, moved_to(GameState::Installed)).await;
    assert!(seen.iter().any(|e| matches!(
        e,
        EngineEvent::GameExited { game_id, summary }
            if *game_id == id && summary.exit_code == Some(3)
    )));
    assert_eq!(bed.read("games/70/video.ini"), "host video");
    engine.shutdown().await;
}

#[tokio::test]
async fn an_action_that_needs_unowned_dlc_starts_nothing() {
    let bed = Bed::new();
    let dlc = CanonicalId::steam(71);
    let id = bed.seed(70, |game| {
        game.actions[0].requires_dlc = Some(dlc.clone());
        game.dlc = vec![DlcEntry {
            canonical_id: Some(dlc.clone()),
            name: "Extra".into(),
            ..Default::default()
        }];
    });
    let (engine, _) = bed.open().await;
    let mut play = request(id);
    play.action = Some("play".into());

    let refused = engine.launch(play.clone()).await.unwrap_err();
    assert_eq!(refused.code, "launch.dlcRequired", "{}", refused.message);
    assert!(bed.runner.specs().is_empty());
    let game = engine.game(id).await.unwrap().unwrap();
    assert_eq!(game.state, GameState::Installed);

    let owned = crate::DlcInput {
        canonical_id: Some(dlc),
        name: "Extra".into(),
        owned: true,
        ..Default::default()
    };
    engine.set_dlc(id, vec![owned]).await.unwrap();
    engine.launch(play).await.unwrap();
    bed.runner.exit(0);
    engine.shutdown().await;
}

#[tokio::test]
async fn stop_kills_the_games_process_tree() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let idle = engine.stop(id).await.unwrap_err();
    assert_eq!(idle.code, "game.notRunning");

    engine.launch(request(id)).await.unwrap();
    engine.stop(id).await.unwrap();
    assert_eq!(bed.runner.killed_trees(), [std::process::id()]);
    bed.runner.exit(1);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_suspended_game_is_reported_and_held() {
    let bed = Bed::new();
    let id = bed.game(70);
    let mut config = bed.config();
    config.process_runner = std::sync::Arc::new(Freezes(bed.runner.clone()));
    config.providers = vec![Builtin::new("built", false)];
    let (engine, _) = LapisEngine::open(config).await.unwrap();
    let mut events = engine.subscribe();
    let idle = engine.suspend_game(id).await.unwrap_err();
    assert_eq!(idle.code, "game.notRunning");
    engine.launch(request(id)).await.unwrap();
    until(&mut events, moved_to(GameState::Running)).await;

    engine.suspend_game(id).await.unwrap();
    engine.suspend_game(id).await.unwrap();

    let seen = until(&mut events, moved_to(GameState::Suspended)).await;
    assert!(seen.contains(&EngineEvent::GameSuspended { game_id: id }));
    let game = engine.game(id).await.unwrap().unwrap();
    assert_eq!(game.state, GameState::Suspended);
    assert!(!game.capabilities.can_play && !game.capabilities.can_uninstall);
    let held = [
        engine.launch(request(id)).await.map(drop),
        engine.snapshot_saves(request(id)).await.map(drop),
        engine.restore_saves(request(id), "x").await.map(drop),
        engine.set_save_paths(id, Vec::new()).await.map(drop),
        engine.enqueue(bed.transfer(70, "built")).await.map(drop),
    ];
    for result in held {
        assert_eq!(result.unwrap_err().code, "game.running");
    }

    engine.resume_game(id).await.unwrap();
    engine.resume_game(id).await.unwrap();

    let seen = until(&mut events, moved_to(GameState::Running)).await;
    assert_eq!(
        seen.iter()
            .filter(|e| matches!(e, EngineEvent::GameResumed { .. }))
            .count(),
        1
    );
    bed.runner.exit(0);
    until(&mut events, moved_to(GameState::Installed)).await;
    engine.shutdown().await;
}

#[tokio::test]
async fn a_runner_that_cannot_freeze_refuses_to_suspend() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    engine.launch(request(id)).await.unwrap();

    let refused = engine.suspend_game(id).await.unwrap_err();

    assert_eq!(refused.code, "game.suspendUnsupported");
    bed.runner.exit(0);
    engine.shutdown().await;
}

/// The fake runner, able to freeze.
#[derive(Debug)]
struct Freezes(std::sync::Arc<crate::test_support::FakeRunner>);

impl lapis_launch::ProcessRunner for Freezes {
    fn spawn(
        &self,
        spec: &lapis_launch::ProcessSpec,
    ) -> std::io::Result<Box<dyn lapis_launch::RunningProcess>> {
        self.0.spawn(spec)
    }

    fn kill_tree(&self, pid: u32) -> std::io::Result<()> {
        self.0.kill_tree(pid)
    }

    fn suspend_tree(
        &self,
        pid: u32,
        mark: u64,
        journal: &mut lapis_launch::SuspendJournal<'_>,
    ) -> std::io::Result<()> {
        journal(&[lapis_launch::ProcessMark { pid, mark }])
    }

    fn resume_tree(&self, _processes: &[lapis_launch::ProcessMark]) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn a_launch_reports_saves_changed_outside_even_when_it_fails() {
    let bed = Bed::new();
    let id = bed.seed(70, |game| {
        game.scripts.pre_launch = Some(ScriptHook::new("hooks/before"));
        game.scripts.pre_launch.as_mut().unwrap().continue_on_error = false;
    });
    let mut config = bed.config();
    config.process_runner = std::sync::Arc::new(FailingHooks(bed.runner.clone()));
    let (engine, _) = LapisEngine::open(config).await.unwrap();
    let on = lapis_domain::ScriptsSettings {
        enabled: true,
        ..Default::default()
    };
    engine.set_scripts_settings(on).await.unwrap();
    engine.snapshot_saves(request(id)).await.unwrap();
    bed.put("games/70/save/slot", "elsewhere");
    let mut events = engine.subscribe();

    let failed = engine.launch(request(id)).await.unwrap_err();
    assert_eq!(failed.code, "launch.scriptFailed");
    assert_eq!(failed.notices, [LaunchNotice::ChangedOutside]);
    until(&mut events, |e| {
        *e == EngineEvent::SaveConflict {
            game_id: id,
            reason: ConflictReason::ChangedOutside,
            save_id: None,
        }
    })
    .await;
    engine.shutdown().await;
}

/// Every hook exits with 1.
#[derive(Debug)]
struct FailingHooks(std::sync::Arc<crate::test_support::FakeRunner>);

impl lapis_launch::ProcessRunner for FailingHooks {
    fn spawn(
        &self,
        spec: &lapis_launch::ProcessSpec,
    ) -> std::io::Result<Box<dyn lapis_launch::RunningProcess>> {
        if spec.program.ends_with("game.exe") {
            return self.0.spawn(spec);
        }
        Ok(Box::new(Failed))
    }

    fn kill_tree(&self, pid: u32) -> std::io::Result<()> {
        self.0.kill_tree(pid)
    }
}

struct Failed;

impl lapis_launch::RunningProcess for Failed {
    fn id(&self) -> Option<u32> {
        None
    }

    fn wait(&mut self) -> lapis_launch::ProcessFuture<'_, Option<i32>> {
        Box::pin(async { Ok(Some(1)) })
    }

    fn kill(&mut self) -> lapis_launch::ProcessFuture<'_, ()> {
        Box::pin(async { Ok(()) })
    }
}
