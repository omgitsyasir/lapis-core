use serde_json::json;

use crate::test_ipc::{Client, Rig};
use crate::test_poll::{eventually, saved};

#[tokio::test]
async fn a_snapshot_is_recorded_now_and_marked_as_taken_by_hand() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;

    rig.bed.put("games/70/save/slot", "at the boss");
    let answer = client.call("takeSnapshot", json!({"label": "Boss"})).await;
    assert_eq!(answer["result"], json!({"scheduled": true}), "{answer}");
    eventually("the labelled save", || saved(&rig, &engine, game, 2)).await;
    // The save is recorded first and marked after, in a second step.
    eventually("its label", || async {
        let saves = rig.saves(&engine, game).await;
        saves[1].label.as_deref() == Some("Boss")
    })
    .await;
    let saves = rig.saves(&engine, game).await;
    assert_eq!(saves[1].reason.as_deref(), Some("manual"));

    rig.bed.put("games/70/save/slot", "after the boss");
    let answer = client.call("takeSnapshot", json!({})).await;
    assert_eq!(answer["result"]["scheduled"], true);
    eventually("the unlabelled save", || saved(&rig, &engine, game, 3)).await;
    eventually("its reason", || async {
        let saves = rig.saves(&engine, game).await;
        saves[2].reason.as_deref() == Some("manual")
    })
    .await;
    assert_eq!(rig.saves(&engine, game).await[2].label, None);

    // Nothing changed: the latest save is marked, and keeps the reason it had.
    let head = rig.saves(&engine, game).await.remove(2);
    let store = &engine.inner().store;
    store
        .set_save_reason(game, &head.save_id, Some("preUpdate"))
        .unwrap();
    client.call("takeSnapshot", json!({"label": "Again"})).await;
    eventually("the label on the latest save", || async {
        let saves = rig.saves(&engine, game).await;
        saves.last().and_then(|s| s.label.as_deref()) == Some("Again")
    })
    .await;
    let saves = rig.saves(&engine, game).await;
    assert_eq!(saves.len(), 3);
    assert_eq!(saves[2].reason.as_deref(), Some("preUpdate"));

    let long = "l".repeat(129);
    let answer = client.call("takeSnapshot", json!({"label": long})).await;
    assert_eq!(answer["error"]["code"], -32602, "{answer}");
    let answer = client
        .call("takeSnapshot", json!({"label": "l".repeat(128)}))
        .await;
    assert_eq!(answer["result"]["scheduled"], true);
    rig.exit(70);
    engine.shutdown().await;
}
