use lapis_domain::{CanonicalId, DiagnosticFilter};
use serde_json::{Value, json};

use crate::LapisEngine;
use crate::test_ipc::{Client, Rig, Told};

async fn mismatches(engine: &LapisEngine) -> usize {
    let logged = engine.diagnostics(DiagnosticFilter::default()).await;
    let logged = logged.unwrap().into_iter();
    logged.filter(|d| d.code == "ipc.appIdMismatch").count()
}

fn who(app_id: Value) -> Value {
    json!({"platform": "steam", "userId": "player-1234", "appId": app_id})
}

async fn hello(run: &Told) -> Value {
    let mut client = Client::connect(&run.endpoint).await;
    client.call("hello", json!({"token": run.token})).await
}

#[tokio::test]
async fn an_app_id_is_kept_with_the_session_and_a_mismatch_noted_once() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;

    let answer = client.call("userIdentity", who(json!("70"))).await;
    assert_eq!(answer["result"], json!({}), "{answer}");
    let open = engine.inner().store.list_open_sessions().unwrap();
    assert_eq!(open[0].app_id.as_deref(), Some("70"));
    assert_eq!(serde_json::to_value(&open[0]).unwrap()["appId"], "70");
    assert_eq!(mismatches(&engine).await, 0);

    for other in ["71", "72"] {
        let answer = client.call("userIdentity", who(json!(other))).await;
        assert_eq!(answer["result"], json!({}), "{answer}");
    }
    assert_eq!(mismatches(&engine).await, 1);
    let open = engine.inner().store.list_open_sessions().unwrap();
    assert_eq!(open[0].app_id.as_deref(), Some("72"));

    for bad in [
        json!("a b"),
        json!("é"),
        json!(""),
        json!("a".repeat(65)),
        json!(70),
    ] {
        let answer = client.call("userIdentity", who(bad.clone())).await;
        assert_eq!(answer["error"]["code"], -32602, "{bad}: {answer}");
    }
    let edge = client
        .call("userIdentity", who(json!("a".repeat(64))))
        .await;
    assert_eq!(edge["result"], json!({}));
    rig.exit(70);
    engine.shutdown().await;
}

#[tokio::test]
async fn an_app_id_on_another_platform_is_no_mismatch() {
    let rig = Rig::new();
    let game = rig.bed.seed(70, |g| {
        g.save_paths[0].store = Some("gog".into());
    });
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;
    let elsewhere = json!({"platform": "gog", "userId": "player-1234", "appId": "999"});
    let answer = client.call("userIdentity", elsewhere).await;
    assert_eq!(answer["result"], json!({}), "{answer}");
    assert_eq!(mismatches(&engine).await, 0);
    rig.exit(70);
    engine.shutdown().await;
}

#[tokio::test]
async fn hello_names_the_platform_of_a_game_that_has_one() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let long = rig.bed.seed(80, |g| {
        let namespace = "a-namespace-much-longer-than-thirty-two";
        g.canonical_id = CanonicalId::parse(&format!("{namespace}:80")).unwrap();
    });
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let answer = hello(&run).await;
    assert_eq!(answer["result"]["platform"], "steam", "{answer}");
    assert_eq!(answer["result"]["protocolVersion"], 1);

    let other = rig.launch(&engine, long).await;
    let answer = hello(&other).await;
    assert!(answer["result"]["gameId"].is_string(), "{answer}");
    assert_eq!(answer["result"].get("platform"), None, "{answer}");
    rig.exit(70);
    rig.exit(80);
    engine.shutdown().await;
}
