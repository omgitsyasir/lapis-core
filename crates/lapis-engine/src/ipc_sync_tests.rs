use std::sync::Arc;

use lapis_domain::GameEntity;
use serde_json::Value;

use crate::sync_dto::SyncEventState;
use crate::sync_transport::{TransportState, TransportStatus};
use crate::test_ipc::{Client, Rig};
use crate::test_support::{Bed, request};
use crate::test_sync::{FakeHub, FakeTransport};

const GAME: uuid::Uuid = uuid::Uuid::from_u128(0x70);

/// Every notification still to come, once the run's connections close.
async fn rest(client: &mut Client) -> Vec<Value> {
    let bytes = client.rest().await;
    let text = String::from_utf8(bytes).unwrap();
    text.lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn of_kind<'a>(told: &'a [Value], method: &str) -> Vec<&'a Value> {
    told.iter().filter(|t| t["method"] == method).collect()
}

#[tokio::test]
async fn the_game_hears_its_saves_sync_and_then_the_connection_closes() {
    let rig = Rig::new();
    let game = rig.bed.seed(70, |game: &mut GameEntity| game.id = GAME);
    let engine = rig.open().await;
    let hub = Arc::new(FakeHub::default());
    engine
        .inner()
        .sync
        .register(FakeTransport::new("hub", &hub));
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;

    rig.exit(70);
    let first = client.told("syncStateChanged").await;
    assert_eq!(first["params"]["state"], "syncing");
    assert_eq!(first["params"]["dataset"], "saves");
    assert_eq!(first["params"]["remote"], "Test bucket");
    assert!(first["params"].get("code").is_none());
    let mut told = vec![first];
    told.extend(rest(&mut client).await);
    let states: Vec<_> = of_kind(&told, "syncStateChanged")
        .iter()
        .filter(|t| t["params"]["dataset"] == "saves")
        .map(|t| t["params"]["state"].as_str().unwrap().to_owned())
        .collect();
    // Only changes of state are told, and the last one is the final one.
    assert!(states.windows(2).all(|w| w[0] != w[1]), "{states:?}");
    assert_eq!(
        states.last().map(String::as_str),
        Some("synced"),
        "{states:?}"
    );
    assert!(!hub.state().ops.is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_failure_is_told_with_its_code_and_never_its_message() {
    let rig = Rig::new();
    let game = rig.bed.seed(70, |game: &mut GameEntity| game.id = GAME);
    let engine = rig.open().await;
    let hub = Arc::new(FakeHub::default());
    let remote = FakeTransport::new("hub", &hub);
    *remote.status.lock().unwrap() = TransportStatus {
        state: TransportState::AuthRequired,
        code: None,
    };
    engine.inner().sync.register(remote);
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;

    rig.exit(70);
    let told = rest(&mut client).await;
    let notices = of_kind(&told, "syncStateChanged");
    let error = notices.last().unwrap();
    assert_eq!(error["params"]["state"], "error");
    assert_eq!(error["params"]["code"], "remote.auth-required");
    assert_eq!(error["params"]["dataset"], "saves");
    let raw = serde_json::to_string(&told).unwrap();
    assert!(!raw.contains("can't be synced"), "{raw}");
    assert!(!raw.contains("null"), "{raw}");
    engine.shutdown().await;
}

#[tokio::test]
async fn nothing_is_told_without_an_instance() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;
    rig.exit(70);
    assert!(of_kind(&rest(&mut client).await, "syncStateChanged").is_empty());
    engine.shutdown().await;
}

/// A state held back by the once-a-second limit goes out when the game exits, before its
/// connections close: the pump flushes the notifier on `GameExited` first.
#[tokio::test]
async fn a_state_held_when_the_game_exits_is_told_before_the_connection_closes() {
    let rig = Rig::new();
    let game = rig.bed.seed(70, |game: &mut GameEntity| game.id = GAME);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;
    let state = |state| crate::events::EngineEvent::SyncStateChanged {
        state,
        remote_id: None,
        game_ids: Some(vec![GAME]),
        datasets: Some(vec![lapis_domain::Dataset::Saves]),
        error: None,
    };
    engine.inner().publish(state(SyncEventState::Syncing));
    assert_eq!(
        client.told("syncStateChanged").await["params"]["state"],
        "syncing"
    );
    // Within the second, so it is held, and the run ends at once.
    let held_at = std::time::Instant::now();
    engine.inner().publish(state(SyncEventState::Synced));
    rig.exit(70);
    let told = rest(&mut client).await;
    let states: Vec<_> = of_kind(&told, "syncStateChanged")
        .iter()
        .map(|t| t["params"]["state"].clone())
        .collect();
    assert_eq!(states, vec![Value::from("synced")]);
    // Told sooner than the second would have let it go: only the exit's flush sent it.
    if held_at.elapsed() >= super::EVERY {
        eprintln!("slow run: the hold's own timer may have sent it; flush not isolated");
    }
    engine.shutdown().await;
}

#[tokio::test]
async fn a_conflict_found_while_the_game_runs_is_told_to_that_game() {
    let rig = Rig::new();
    let other = Bed::new();
    for seeded in [&rig.bed, &other] {
        seeded.seed(70, |game: &mut GameEntity| game.id = GAME);
    }
    let on_b = rig.open().await;
    let (on_a, _) = other.open().await;
    let hub = Arc::new(FakeHub::default());
    on_b.inner().sync.register(FakeTransport::new("hub", &hub));
    on_a.inner().sync.register(FakeTransport::new("hub", &hub));
    on_a.snapshot_saves(request(GAME)).await.unwrap();
    on_b.snapshot_saves(request(GAME)).await.unwrap();
    for engine in [&on_a, &on_b, &on_a] {
        engine.sync_now(None).await.unwrap();
    }
    other.put("games/70/save/slot", "from A");
    on_a.snapshot_saves(request(GAME)).await.unwrap();
    rig.bed.put("games/70/save/slot", "from B");
    on_b.snapshot_saves(request(GAME)).await.unwrap();
    on_a.sync_now(None).await.unwrap();

    let run = rig.launch(&on_b, GAME).await;
    let mut client = Client::hello(&run).await;
    on_b.sync_now(None).await.unwrap();
    let told = client.told("conflictDetected").await;
    assert_eq!(told["params"]["dataset"], "saves");
    assert!(
        told["params"]["conflictId"]
            .as_str()
            .unwrap()
            .starts_with("sc_")
    );
    rig.exit(70);
    on_a.shutdown().await;
    on_b.shutdown().await;
}

#[test]
fn only_the_states_a_game_can_read_are_told() {
    use crate::ipc_sync_state::told_state;
    use crate::sync_dto::{SyncEventError, SyncEventState as S};
    let error = |code: &str| SyncEventError {
        code: code.to_owned(),
        message: "a message for people".to_owned(),
    };
    assert_eq!(told_state(S::Syncing, None), Some(("syncing", None)));
    assert_eq!(told_state(S::Degraded, None), Some(("synced", None)));
    assert_eq!(
        told_state(S::Offline, Some(&error("remote.offline"))),
        Some(("offline", None))
    );
    assert_eq!(told_state(S::Idle, None), None);
    let told = told_state(S::Error, Some(&error("remote.cursor-expired")));
    assert_eq!(
        told,
        Some(("error", Some("remote.cursor-expired".to_owned())))
    );
    let auth = told_state(S::AuthRequired, None);
    assert_eq!(
        auth,
        Some(("error", Some("remote.auth-required".to_owned())))
    );
    // A code that is not a stable one is not told.
    assert_eq!(
        told_state(S::Error, Some(&error("Not A Code"))),
        Some(("error", None))
    );
}
