use std::sync::PoisonError;

use serde_json::json;

use super::*;
use crate::test_ipc::{Client, Rig};

#[tokio::test]
async fn a_game_with_too_many_names_is_refused() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;
    // As if the run had used them all, without storing each.
    {
        let inner = engine.inner();
        let ipc = inner.ipc.lock().unwrap_or_else(PoisonError::into_inner);
        let runs = &ipc.as_ref().unwrap().runs;
        let token = Token::new(run.token.clone());
        let mut n = 0;
        while runs.admit_name(game, &token, &n.to_string()) {
            n += 1;
        }
        assert_eq!(n, 10_000);
    }

    let report = json!({"platform": "steam", "apiName": "new"});
    let answer = client.call("achievementUnlocked", report).await;
    assert_eq!(
        answer["error"]["data"]["code"], "ipc.tooManyAchievements",
        "{answer}"
    );
    assert!(engine.achievements(game).await.unwrap().is_empty());
    let held = json!({"platform": "steam", "apiName": "0"});
    let answer = client.call("achievementUnlocked", held).await;
    assert_eq!(answer["result"]["firstUnlock"], true, "{answer}");
    rig.exit(70);
    engine.shutdown().await;
}
