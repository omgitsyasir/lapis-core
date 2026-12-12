use chrono::Utc;
use lapis_domain::{GameState, Os, Runtime, select_profile};
use lapis_saves::{HostEnv, ResolveContext, apply_profile};

use super::*;
use crate::test_support::Fixture;

/// What an engine that stopped mid-run leaves: a claimed game, its profile swapped in and,
/// unless `process` is `None`, an open session.
fn interrupted(f: &Fixture, process: Option<(u32, Option<u64>)>) -> Option<Uuid> {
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
    process.map(|(pid, started)| {
        let session = f.store.start_session(f.game, "pc", Utc::now()).unwrap();
        f.store
            .set_session_process(session.id, pid, started)
            .unwrap();
        session.id
    })
}

#[tokio::test]
async fn recovery_leaves_a_live_game_untouched() {
    let f = Fixture::new();
    let pid = std::process::id();
    let session = interrupted(&f, Some((pid, liveness::start_mark(pid)))).unwrap();

    let (_launcher, report) = f.open_on(Os::Windows).await;

    assert_eq!(report.still_running, [f.game]);
    assert_eq!(
        report,
        RecoveryReport {
            still_running: vec![f.game],
            ..Default::default()
        }
    );
    assert_eq!(f.state(), GameState::Running);
    assert_eq!(f.read("game/video.ini"), "tv video");
    assert_eq!(f.store.list_open_sessions().unwrap()[0].id, session);
}

#[tokio::test]
async fn recovery_abandons_dead_sessions_and_restores_configs() {
    let pid = std::process::id();
    let reused = liveness::start_mark(pid).map(|s| s - 1000);
    for process in [Some((u32::MAX - 7, None)), Some((pid, reused)), None] {
        let f = Fixture::new();
        let session = interrupted(&f, process);

        let (_launcher, report) = f.open_on(Os::Windows).await;

        assert_eq!(report.abandoned_sessions, Vec::from_iter(session));
        assert_eq!(report.released_games, [f.game]);
        assert_eq!(report.restored_profiles, [f.game]);
        assert!(report.still_running.is_empty() && report.failed.is_empty());
        assert_eq!(f.state(), GameState::Installed);
        assert_eq!(f.read("game/video.ini"), "host video");
        assert!(f.store.list_open_sessions().unwrap().is_empty());
        assert_eq!(f.entity().playtime.session_count(), 0);
    }
}

#[tokio::test]
async fn a_run_that_ended_unseen_is_counted_up_to_its_last_sign() {
    let f = Fixture::new();
    f.store.claim_running(f.game).unwrap();
    let started = Utc::now() - chrono::TimeDelta::seconds(100);
    let session = f.store.start_session(f.game, "pc", started).unwrap();
    let seen = started + chrono::TimeDelta::seconds(40);
    f.store.touch_session(session.id, seen).unwrap();

    let (_launcher, report) = f.open_on(Os::Windows).await;

    assert_eq!(report.estimated_sessions, [session.id]);
    assert!(report.abandoned_sessions.is_empty() && report.failed.is_empty());
    assert_eq!(f.entity().playtime.total_seconds(), 40);
}
