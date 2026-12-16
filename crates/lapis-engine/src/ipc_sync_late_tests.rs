//! A connection that arrives while a dataset of its run is `syncing`, `error` or `offline` is
//! told so right after its `hello` answer, by a real IPC client.

use lapis_domain::{Dataset, GameEntity};
use serde_json::{Value, json};

use crate::events::EngineEvent;
use crate::sync_dto::{SyncEventError, SyncEventState};
use crate::test_ipc::{Client, Rig};

const GAME: uuid::Uuid = uuid::Uuid::from_u128(0x71);

fn state(state: SyncEventState, datasets: &[Dataset]) -> EngineEvent {
    EngineEvent::SyncStateChanged {
        state,
        remote_id: None,
        game_ids: Some(vec![GAME]),
        datasets: Some(datasets.to_vec()),
        error: None,
    }
}

/// Connected and through the handshake, with the lines that came right after the answer: the
/// answer is the first line, so what is read next is what followed it.
async fn arrive(endpoint: &str, token: &str) -> Client {
    let mut client = Client::connect(endpoint).await;
    client.send("hello", json!({"token": token})).await;
    let answer = client.receive().await.expect("closed");
    assert!(answer["result"]["gameId"].is_string(), "{answer}");
    client
}

async fn next_dataset(client: &mut Client) -> (Value, Value) {
    let line = client.receive().await.expect("closed");
    assert_eq!(line["method"], "syncStateChanged", "{line}");
    (
        line["params"]["state"].clone(),
        line["params"]["dataset"].clone(),
    )
}

#[tokio::test]
async fn a_companion_that_connects_mid_pass_is_told_the_state_right_after_hello() {
    let rig = Rig::new();
    let game = rig.bed.seed(70, |game: &mut GameEntity| game.id = GAME);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut early = Client::hello(&run).await;

    engine
        .inner()
        .publish(state(SyncEventState::Syncing, &[Dataset::Saves]));
    let told = early.told("syncStateChanged").await;
    assert_eq!(told["params"]["state"], "syncing");

    let mut late = arrive(&run.endpoint, &run.token).await;
    assert_eq!(
        next_dataset(&mut late).await,
        (json!("syncing"), json!("saves"))
    );

    // The connection that was there is not told again: its next notice is the new state.
    engine
        .inner()
        .publish(state(SyncEventState::Offline, &[Dataset::Saves]));
    let told = early.told("syncStateChanged").await;
    assert_eq!(told["params"]["state"], "offline", "{told}");
    engine.shutdown().await;
}

#[tokio::test]
async fn every_dataset_that_is_not_synced_is_told_in_order_and_before_any_other_notification() {
    let rig = Rig::new();
    let game = rig.bed.seed(70, |game: &mut GameEntity| game.id = GAME);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut early = Client::hello(&run).await;

    let both = [Dataset::Saves, Dataset::Library];
    engine
        .inner()
        .publish(state(SyncEventState::Offline, &both));
    let history = [Dataset::History];
    let failed = EngineEvent::SyncStateChanged {
        state: SyncEventState::Error,
        remote_id: None,
        game_ids: Some(vec![GAME]),
        datasets: Some(history.to_vec()),
        error: Some(SyncEventError {
            code: "remote.cursor-expired".into(),
            message: "not for games".into(),
        }),
    };
    engine.inner().publish(failed);
    engine
        .inner()
        .publish(state(SyncEventState::Synced, &[Dataset::Playtime]));
    for _ in 0..3 {
        early.told("syncStateChanged").await;
    }

    let mut late = arrive(&run.endpoint, &run.token).await;
    // Sent to the run while the connection is arriving, and after what it is told on arrival.
    let suspended = engine.suspend_game(game).await;
    assert!(suspended.is_ok());
    let first = next_dataset(&mut late).await;
    let second = next_dataset(&mut late).await;
    let third = next_dataset(&mut late).await;
    // By dataset name; `playtime` is synced and so is not told.
    assert_eq!(first, (json!("error"), json!("history")));
    assert_eq!(second, (json!("offline"), json!("library")));
    assert_eq!(third, (json!("offline"), json!("saves")));
    let line = late.receive().await.expect("closed");
    assert_eq!(line["method"], "suspended", "{line}");
    engine.resume_game(game).await.unwrap();
    engine.shutdown().await;
}

#[tokio::test]
async fn a_run_whose_datasets_are_all_synced_is_told_nothing_on_arrival() {
    let rig = Rig::new();
    let game = rig.bed.seed(70, |game: &mut GameEntity| game.id = GAME);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut early = Client::hello(&run).await;

    engine
        .inner()
        .publish(state(SyncEventState::Synced, &[Dataset::Saves]));
    early.told("syncStateChanged").await;

    let mut late = arrive(&run.endpoint, &run.token).await;
    let id = late.send("sessionInfo", json!({})).await;
    let line = late.receive().await.expect("closed");
    assert_eq!(line["id"], id, "the answer is the next line: {line}");
    engine.shutdown().await;
}
