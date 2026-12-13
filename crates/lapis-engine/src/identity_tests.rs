use lapis_domain::{GameState, LaunchAction, SetupStatus};
use tokio::sync::broadcast::error::TryRecvError;
use uuid::Uuid;

use crate::test_support::{Bed, until};
use crate::{EngineError, EngineEvent, LapisEngine};

fn changed(id: Uuid) -> impl Fn(&EngineEvent) -> bool {
    move |event| *event == EngineEvent::GameChanged { game_id: id }
}

async fn code<T: std::fmt::Debug>(
    result: impl Future<Output = Result<T, EngineError>>,
) -> &'static str {
    result.await.unwrap_err().code
}

#[tokio::test]
async fn a_catalog_game_is_added_with_nothing_to_run() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();

    let game = engine
        .add_catalog_game("steam:620".into(), "Portal 2".into())
        .await
        .unwrap();

    assert_eq!(game.state, GameState::Catalog);
    assert_eq!(game.title, "Portal 2");
    assert!(game.install_dir.is_none() && game.sources.is_empty());
    assert_eq!(game.capabilities.setup, SetupStatus::NotInstalled);
    let stored = engine.game(game.id).await.unwrap().unwrap();
    assert_eq!(stored.canonical_id, game.canonical_id);
    until(&mut events, changed(game.id)).await;
    engine.shutdown().await;
}

#[tokio::test]
async fn adding_refuses_a_taken_id_and_bad_input() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let before = engine.game(id).await.unwrap().unwrap();

    let taken = engine.add_catalog_game("steam:70".into(), "Other".into());
    assert_eq!(code(taken).await, "game.idInUse");
    assert_eq!(engine.game(id).await.unwrap().unwrap(), before);
    let bad_id = engine.add_catalog_game("not an id".into(), "Game".into());
    assert_eq!(code(bad_id).await, "game.invalidId");
    for title in ["", "   "] {
        let empty = engine.add_catalog_game("steam:71".into(), title.into());
        assert_eq!(code(empty).await, "game.invalidDetails");
    }
    assert_eq!(engine.games().await.unwrap().len(), 1);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_relink_keeps_the_record_and_says_so() {
    let bed = Bed::new();
    let id = bed.seed(70, |game| game.user.favorite = true);
    let (engine, _) = bed.open().await;
    let before = engine.game(id).await.unwrap().unwrap();
    let mut events = engine.subscribe();

    let game = engine.relink_game(id, "steam:71".into()).await.unwrap();

    assert_eq!(game.id, id);
    assert_eq!(game.canonical_id.to_string(), "steam:71");
    assert_eq!(game.install_dir, before.install_dir);
    assert_eq!(game.actions, before.actions);
    assert_eq!(game.playtime, before.playtime);
    assert_eq!(game.user, before.user);
    let shown = engine.game(id).await.unwrap().unwrap();
    assert_eq!(shown.canonical_id, game.canonical_id);
    until(&mut events, changed(id)).await;

    let same = engine.relink_game(id, "steam:71".into()).await.unwrap();
    assert_eq!(same.canonical_id, game.canonical_id);
    assert!(matches!(events.try_recv(), Err(TryRecvError::Empty)));
    engine.shutdown().await;
}

#[tokio::test]
async fn a_relink_is_refused_for_a_taken_id_a_busy_game_and_bad_input() {
    let bed = Bed::new();
    let id = bed.game(70);
    let _other = bed.game(71);
    let (engine, _) = bed.open().await;
    // Seeded after startup, which would recover them.
    let running = bed.seed(72, |game| game.state = GameState::Running);
    let queued = bed.seed(73, |game| game.state = GameState::Queued);

    let taken = engine.relink_game(id, "steam:71".into());
    assert_eq!(code(taken).await, "game.idInUse");
    let busy = engine.relink_game(running, "steam:80".into());
    assert_eq!(code(busy).await, "game.running");
    let queue = engine.relink_game(queued, "steam:81".into());
    assert_eq!(code(queue).await, "transfer.active");
    let bad = engine.relink_game(id, "nope".into());
    assert_eq!(code(bad).await, "game.invalidId");
    let unknown = engine.relink_game(Uuid::new_v4(), "steam:82".into());
    assert_eq!(code(unknown).await, "game.notFound");
    assert_eq!(
        engine
            .game(id)
            .await
            .unwrap()
            .unwrap()
            .canonical_id
            .to_string(),
        "steam:70"
    );
    engine.shutdown().await;
}

async fn setup(engine: &LapisEngine, id: Uuid) -> SetupStatus {
    engine.game(id).await.unwrap().unwrap().capabilities.setup
}

#[tokio::test]
async fn a_staged_game_is_ready_once_it_has_an_action() {
    let bed = Bed::new();
    let id = bed.seed(70, |game| {
        game.state = GameState::Staged;
        game.state_detail = Some(lapis_store::NEEDS_ACTION.into());
        game.actions.clear();
    });
    let (engine, _) = bed.open().await;
    assert_eq!(setup(&engine, id).await, SetupStatus::NeedsSetup);

    let play = vec![LaunchAction::primary("Play", "game.exe")];
    let game = engine.set_actions(id, play).await.unwrap();

    assert_eq!(game.capabilities.setup, SetupStatus::Ready);
    assert_eq!(setup(&engine, id).await, SetupStatus::Ready);
    engine.shutdown().await;
}
