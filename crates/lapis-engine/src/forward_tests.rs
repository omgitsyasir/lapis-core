use chrono::Utc;
use lapis_domain::{CanonicalId, GameEntity, GameSourceKind, Os, TransferJob, TransferKind};
use lapis_launch::ExitSummary;
use lapis_saves::HostEnv;

use super::*;

/// A forwarder over an installed game, fed by hand through channels that hold one event.
struct Fed {
    store: Arc<Store>,
    game: Uuid,
    transfers: broadcast::Sender<TransferEvent>,
    launches: broadcast::Sender<LaunchEvent>,
    events: broadcast::Receiver<EngineEvent>,
    forwarder: Forwarder,
}

impl Fed {
    async fn new() -> Self {
        let store = Arc::new(Store::open_in_memory().unwrap());
        let mut game = GameEntity::new(CanonicalId::steam(70), "Game");
        game.state = GameState::Installed;
        let game = store.upsert_game(&game).unwrap();
        let transfers = broadcast::Sender::new(1);
        let launches = broadcast::Sender::new(1);
        let sender = broadcast::Sender::new(64);
        let events = sender.subscribe();
        let host = HostEnv::new(Os::Windows, "home");
        let log = Log::new(Arc::clone(&store), sender.clone(), &host);
        let forwarder = Forwarder::start(
            Arc::clone(&store),
            Arc::new(log),
            sender,
            transfers.subscribe(),
            launches.subscribe(),
            mpsc::unbounded_channel().1,
            Arc::default(),
        )
        .await;
        Self {
            store,
            game,
            transfers,
            launches,
            events,
            forwarder,
        }
    }

    fn started(&self) {
        self.launches
            .send(LaunchEvent::Started {
                game_id: self.game,
                session_id: None,
                pid: None,
            })
            .unwrap();
    }

    /// The next event that isn't a log entry.
    async fn next(&mut self) -> EngineEvent {
        loop {
            let waiting =
                tokio::time::timeout(std::time::Duration::from_secs(20), self.events.recv());
            let event = waiting.await.expect("no event").unwrap();
            if !matches!(event, EngineEvent::Diagnostic { .. }) {
                return event;
            }
        }
    }

    /// The codes of the logged entries, oldest first.
    fn logged(&self) -> Vec<String> {
        let mut entries = self.store.diagnostics(&Default::default()).unwrap();
        entries.reverse();
        entries.into_iter().map(|e| e.code).collect()
    }

    fn moved_to(&self, state: GameState) -> EngineEvent {
        EngineEvent::GameStateChanged {
            game_id: self.game,
            state: Some(state),
        }
    }
}

#[tokio::test]
async fn states_are_read_again_after_events_are_lost() {
    let mut fed = Fed::new().await;
    fed.store.claim_running(fed.game).unwrap();
    fed.started();
    fed.next().await;
    assert_eq!(fed.next().await, fed.moved_to(GameState::Running));

    fed.store.release_running(fed.game).unwrap();
    // Sent before the forwarder can run, so the second pushes the first out.
    for game_id in [fed.game, Uuid::new_v4()] {
        let summary = ExitSummary::default();
        let exited = LaunchEvent::Exited { game_id, summary };
        fed.launches.send(exited).unwrap();
    }
    assert_eq!(fed.next().await, EngineEvent::Resync);
    assert!(matches!(fed.next().await, EngineEvent::GameExited { .. }));
    assert_eq!(fed.logged(), ["events.lost"]);

    fed.started();
    fed.next().await;
    assert_eq!(fed.next().await, fed.moved_to(GameState::Running));
    fed.forwarder.finish().await;
}

#[tokio::test]
async fn a_suspended_game_is_reported_and_left_alone_until_it_resumes() {
    let mut fed = Fed::new().await;
    let game_id = fed.game;
    fed.store.claim_running(game_id).unwrap();
    fed.started();
    fed.next().await;
    fed.next().await;

    fed.store.suspend_running(game_id, Utc::now()).unwrap();
    fed.launches
        .send(LaunchEvent::Suspended { game_id })
        .unwrap();
    assert_eq!(fed.next().await, EngineEvent::GameSuspended { game_id });
    assert_eq!(fed.next().await, fed.moved_to(GameState::Suspended));

    // It has no session here, yet a finished transfer must not read it as `Installed`.
    let mut job = TransferJob::new(TransferKind::Depot, GameSourceKind::Depot, "T", Utc::now());
    job.game_id = Some(game_id);
    job.state = TransferState::Completed;
    fed.transfers.send(TransferEvent::Changed(job)).unwrap();
    assert!(matches!(
        fed.next().await,
        EngineEvent::TransferChanged { .. }
    ));

    fed.launches.send(LaunchEvent::Resumed { game_id }).unwrap();
    assert_eq!(fed.next().await, EngineEvent::GameResumed { game_id });
    assert_eq!(fed.next().await, fed.moved_to(GameState::Running));
    fed.forwarder.finish().await;
}

#[tokio::test]
async fn a_game_only_held_for_a_launch_or_its_saves_is_not_reported_running() {
    let mut fed = Fed::new().await;
    fed.store.claim_running(fed.game).unwrap();
    let mut job = TransferJob::new(TransferKind::Depot, GameSourceKind::Depot, "T", Utc::now());
    job.game_id = Some(fed.game);
    job.state = TransferState::Completed;

    fed.transfers.send(TransferEvent::Changed(job)).unwrap();
    assert!(matches!(
        fed.next().await,
        EngineEvent::TransferChanged { .. }
    ));
    // The launch fails: the game is given back and nothing says so.
    fed.store.release_running(fed.game).unwrap();
    fed.forwarder.finish().await;
    assert!(fed.events.try_recv().is_err());
}

#[tokio::test]
async fn a_companion_that_failed_is_logged() {
    let fed = Fed::new().await;
    let failed = LaunchEvent::CompanionFailed {
        game_id: fed.game,
        reason: "cannot start".to_owned(),
    };
    fed.launches.send(failed).unwrap();
    let Fed {
        store, forwarder, ..
    } = fed;
    forwarder.finish().await;
    let logged = store.diagnostics(&Default::default()).unwrap();
    assert_eq!(logged[0].code, "companion.failed");
    assert_eq!(logged[0].level, DiagnosticLevel::Warning);
}
