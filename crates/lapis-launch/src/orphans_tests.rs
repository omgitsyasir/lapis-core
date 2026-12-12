use std::time::Duration;

use chrono::{TimeDelta, Utc};
use lapis_domain::{GameState, Os, Runtime, SavePathRule, StoreIdentity, select_profile};
use lapis_saves::{HostEnv, ResolveContext, SnapshotStore, StoreUsers, apply_profile};

use super::*;
use crate::test_support::{Fixture, wait_until};
use crate::{ProcessRunner, ProcessSpec, RunningProcess, TokioRunner, store_identity_key};

/// A real process for the orphaned game to be.
fn sleeper(f: &Fixture) -> Box<dyn RunningProcess> {
    let (program, args): (&str, &[&str]) = if cfg!(windows) {
        ("pwsh", &["-NoProfile", "-Command", "Start-Sleep 120"])
    } else {
        ("sleep", &["120"])
    };
    let spec = ProcessSpec {
        program: program.to_owned(),
        args: args.iter().map(|&a| a.to_owned()).collect(),
        working_dir: f.path("game"),
        ..Default::default()
    };
    TokioRunner.spawn(&spec).unwrap()
}

/// What an engine that stopped mid-run leaves behind for `pid`.
fn orphaned(f: &Fixture, pid: u32, record: bool) {
    let game = f.store.claim_running(f.game).unwrap();
    let ctx = ResolveContext {
        env: HostEnv::new(Os::Windows, f.path("home")),
        runtime: Runtime::Native,
        install_dir: f.path("game"),
        prefix: None,
        users: Default::default(),
    };
    let profile = select_profile(&game.config_profiles, "pc", None).unwrap();
    apply_profile(&ctx, &f.path("data"), f.game, profile).unwrap();
    let started = Utc::now() - TimeDelta::seconds(90);
    let session = f.store.start_session(f.game, "pc", started).unwrap();
    f.store
        .set_session_process(session.id, pid, liveness::start_mark(pid))
        .unwrap();
    if record {
        let run = RunRecord {
            session_id: session.id,
            runtime: Runtime::Native,
            prefix: None,
            fingerprint: None,
            users: Default::default(),
            ipc_token: None,
        };
        f.store.set_setting(&run_record_key(f.game), &run).unwrap();
    }
}

#[tokio::test]
async fn an_orphan_that_ends_is_cleaned_up_after() {
    for record in [true, false] {
        let f = Fixture::new();
        f.edit(|g| g.scripts.post_exit = f.hook("post"));
        let mut process = sleeper(&f);
        orphaned(&f, process.id().unwrap(), record);
        let (launcher, report) = f.open_on(Os::Windows).await;
        assert_eq!(report.still_running, [f.game]);
        let mut events = launcher.subscribe();

        process.kill().await.unwrap();
        process.wait().await.unwrap();

        let event = tokio::time::timeout(Duration::from_secs(60), events.recv()).await;
        let Ok(Ok(LaunchEvent::Exited { game_id, summary })) = event else {
            panic!("no exit event: {event:?}");
        };
        assert_eq!(game_id, f.game);
        assert_eq!(summary.exit_code, None);
        assert!(summary.played_seconds >= 90);
        assert_eq!(f.runner.started(), ["post"]);
        assert_eq!(f.state(), GameState::Installed);
        assert_eq!(f.read("game/video.ini"), "host video");
        assert!(f.store.list_open_sessions().unwrap().is_empty());
        assert_eq!(f.entity().playtime.session_count(), 1);
        let head = f.store.save_head_for_device(f.game, Some("pc")).unwrap();
        if record {
            assert_eq!(summary.errors, Vec::<String>::new());
            assert!(summary.save_id.is_some());
            assert_eq!(head.map(|h| h.save_id), summary.save_id);
        } else {
            assert_eq!(summary.errors.len(), 1, "{:?}", summary.errors);
            assert!(summary.save_id.is_none() && head.is_none());
        }
        let left = f.store.setting::<RunRecord>(&run_record_key(f.game));
        assert!(left.unwrap().is_none());
    }
}

#[tokio::test]
async fn an_orphan_is_snapshotted_in_the_account_the_run_was_recorded_with() {
    let f = Fixture::new();
    f.edit(|g| g.save_paths = vec![SavePathRule::file("{InstallDir}/{StoreUserId}", vec![])]);
    f.put("game/7/slot", "seven");
    f.put("game/8/slot", "eight");
    let account = |id: &str| StoreIdentity {
        platform: "steam".to_owned(),
        user_id: id.to_owned(),
        ..Default::default()
    };
    let key = store_identity_key("steam");
    f.store.set_setting(&key, &account("8")).unwrap();
    let mut process = sleeper(&f);
    orphaned(&f, process.id().unwrap(), true);
    let run_key = run_record_key(f.game);
    let mut run: RunRecord = f.store.setting(&run_key).unwrap().unwrap();
    run.users = StoreUsers {
        default_store: "steam".to_owned(),
        identities: vec![account("7")],
    };
    f.store.set_setting(&run_key, &run).unwrap();
    let (launcher, _) = f.open_on(Os::Windows).await;
    let mut events = launcher.subscribe();

    process.kill().await.unwrap();
    process.wait().await.unwrap();

    let event = tokio::time::timeout(Duration::from_secs(60), events.recv()).await;
    let Ok(Ok(LaunchEvent::Exited { summary, .. })) = event else {
        panic!("no exit event: {event:?}");
    };
    let snapshots = SnapshotStore::new(&f.path("data/save-snapshots"), f.game);
    let saved = snapshots.load(&summary.save_id.unwrap()).unwrap();
    assert_eq!(saved.files[0].blake3, lapis_fs::hash_bytes(b"seven"));
}

#[test]
fn a_run_recorded_without_accounts_still_parses() {
    let record = r#"{"sessionId":"00000000-0000-0000-0000-000000000000",
        "runtime":"native","prefix":null,"fingerprint":null}"#;
    let record: RunRecord = serde_json::from_str(record).unwrap();
    assert_eq!(record.users, StoreUsers::default());
}

#[tokio::test]
async fn a_live_orphan_is_left_alone() {
    let f = Fixture::new();
    orphaned(&f, std::process::id(), true);
    let (launcher, _) = f.open_on(Os::Windows).await;
    let mut events = launcher.subscribe();

    // Several polls of the fixture's 20 ms.
    tokio::time::sleep(Duration::from_millis(200)).await;
    launcher.shutdown().await;

    assert!(events.try_recv().is_err());
    assert_eq!(f.state(), GameState::Running);
    assert_eq!(f.read("game/video.ini"), "tv video");
    assert_eq!(f.store.list_open_sessions().unwrap().len(), 1);
}

fn last_seen(f: &Fixture) -> Option<chrono::DateTime<Utc>> {
    f.store.sessions(f.game).unwrap()[0].last_seen
}

/// An open session for `pid` with no start mark, `ago` seconds old.
fn unmarked(f: &Fixture, pid: u32, ago: i64) {
    f.store.claim_running(f.game).unwrap();
    let started = Utc::now() - TimeDelta::seconds(ago);
    let session = f.store.start_session(f.game, "pc", started).unwrap();
    f.store.set_session_process(session.id, pid, None).unwrap();
}

#[tokio::test]
async fn a_reused_pid_no_longer_keeps_a_game_running() {
    let f = Fixture::new();
    let mut process = sleeper(&f);
    let pid = process.id().unwrap();
    unmarked(&f, pid, 90);

    let (_launcher, report) = f.open_on(Os::Windows).await;

    assert_eq!(report.released_games, [f.game]);
    assert!(report.still_running.is_empty());
    assert_eq!(f.state(), GameState::Installed);
    assert!(liveness::start_mark(pid).is_some());
    assert!(f.runner.killed_trees().is_empty());
    process.kill().await.unwrap();
}

#[tokio::test]
async fn an_unmarked_session_is_neither_noted_nor_stopped() {
    let f = Fixture::new();
    let mut process = sleeper(&f);
    unmarked(&f, process.id().unwrap(), 0);
    let before = last_seen(&f);
    let (launcher, report) = f.open_on(Os::Windows).await;
    assert_eq!(report.still_running, [f.game]);

    let refused = launcher.stop(f.game).await;
    assert!(matches!(refused, Err(crate::LaunchError::NotRunning(_))));
    // Several beats of the fixture's 20 ms, and the one at shutdown.
    tokio::time::sleep(Duration::from_millis(100)).await;
    launcher.shutdown().await;

    assert_eq!(last_seen(&f), before);
    assert_eq!(f.state(), GameState::Running);
    assert!(f.runner.killed_trees().is_empty());
    process.kill().await.unwrap();
}

#[tokio::test]
async fn running_games_are_noted_as_seen_until_shutdown() {
    for orphan in [true, false] {
        let f = Fixture::new();
        if orphan {
            orphaned(&f, std::process::id(), true);
        }
        let (launcher, _) = f.open_on(Os::Windows).await;
        if !orphan {
            launcher.launch(f.request()).await.unwrap();
        }
        let first = last_seen(&f);
        wait_until(|| last_seen(&f) > first).await;
        let running = last_seen(&f).unwrap();
        let closing = Utc::now();

        launcher.shutdown().await;

        let seen = last_seen(&f).unwrap();
        assert!(seen >= running && seen >= closing, "{orphan}");
    }
}
