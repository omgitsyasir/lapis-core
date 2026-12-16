//! What a `Service` says without being asked, and how the engine passes it on.

use std::time::Duration;

use lapis_domain::DiagnosticFilter;
use serde_json::{Value, json};

use crate::EngineEvent;
use crate::test_recorder::Recorder;
use crate::test_remote::{run_for, run_until, settle};
use crate::test_service::{Reply, Rig, SECRET, SVC};
use crate::test_support::wait_until;

fn notes(recorder: &Recorder) -> Vec<(String, String, Value)> {
    let all = recorder.all();
    let found = all.into_iter().filter_map(|e| match e {
        EngineEvent::ExtensionNotification { id, method, params } => Some((id, method, params)),
        _ => None,
    });
    found.collect()
}

async fn codes(rig: &Rig) -> Vec<String> {
    let all = rig.engine.diagnostics(DiagnosticFilter::default()).await;
    all.unwrap().into_iter().map(|d| d.code).collect()
}

#[tokio::test]
async fn a_notification_is_forwarded_as_an_extension_notification() {
    let rig = Rig::new().await;
    wait_until(|| rig.running()).await;
    let recorder = Recorder::new(&rig.engine);
    rig.sidecar.say("peerSeen", json!({"name": "providerA"}));
    wait_until(|| !notes(&recorder).is_empty()).await;
    let got = notes(&recorder).remove(0);
    assert_eq!(
        got,
        (
            SVC.to_owned(),
            "peerSeen".to_owned(),
            json!({"name": "providerA"})
        )
    );
}

#[tokio::test]
async fn names_that_a_remote_would_handle_are_forwarded_as_they_are() {
    let rig = Rig::new().await;
    wait_until(|| rig.running()).await;
    let recorder = Recorder::new(&rig.engine);
    for name in ["authorized", "statusChanged", "remoteChanged"] {
        rig.sidecar.say(name, json!({"remoteId": "r1", "ok": true}));
    }
    wait_until(|| notes(&recorder).len() == 3).await;
    let names: Vec<_> = notes(&recorder).into_iter().map(|n| n.1).collect();
    assert_eq!(names, ["authorized", "statusChanged", "remoteChanged"]);
}

#[tokio::test]
async fn notifications_keep_the_order_the_sidecar_sent_them_in() {
    let rig = Rig::new().await;
    wait_until(|| rig.running()).await;
    let recorder = Recorder::new(&rig.engine);
    for n in 0..15 {
        rig.sidecar.say("tick", json!({"n": n}));
    }
    wait_until(|| notes(&recorder).len() == 15).await;
    let order: Vec<_> = notes(&recorder)
        .iter()
        .map(|n| n.2["n"].as_i64().unwrap())
        .collect();
    assert_eq!(order, (0..15).collect::<Vec<_>>());
}

#[tokio::test]
async fn log_is_not_forwarded_and_reaches_the_engine_log() {
    let rig = Rig::new().await;
    wait_until(|| rig.running()).await;
    let recorder = Recorder::new(&rig.engine);
    rig.sidecar
        .say("log", json!({"line": "from the notification"}));
    rig.sidecar.send(true, "from stderr");
    let mut seen = Vec::new();
    for _ in 0..400 {
        let all = rig
            .engine
            .diagnostics(DiagnosticFilter::default())
            .await
            .unwrap();
        seen = all
            .into_iter()
            .filter(|d| d.code == "extension.log")
            .collect();
        if seen.len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let texts: Vec<_> = seen.iter().map(|d| d.message.clone()).collect();
    assert!(
        texts.iter().any(|t| t == "Relay: from the notification"),
        "{texts:?}"
    );
    assert!(texts.iter().any(|t| t == "Relay: from stderr"), "{texts:?}");
    assert!(notes(&recorder).is_empty());
}

#[tokio::test(start_paused = true)]
async fn twenty_notifications_a_second_get_through_and_the_rest_are_reported_once() {
    let rig = Rig::new().await;
    let up = run_until(Duration::from_secs(120), || async { rig.running() }).await;
    assert!(up, "never running; spawned {}", rig.sidecar.spawned());
    let recorder = Recorder::new(&rig.engine);
    for n in 0..25 {
        rig.sidecar.say("tick", json!({"n": n}));
    }
    settle().await;
    let all = run_until(Duration::from_millis(900), || async {
        notes(&recorder).len() == 20
    })
    .await;
    assert!(all, "{} forwarded", notes(&recorder).len());
    let reported = run_until(Duration::from_millis(900), || async {
        codes(&rig)
            .await
            .contains(&"extension.notificationDropped".to_owned())
    })
    .await;
    assert!(reported);
    run_for(Duration::from_millis(100)).await;
    assert_eq!(notes(&recorder).len(), 20);
    let dropped = codes(&rig).await;
    let dropped = dropped
        .iter()
        .filter(|c| *c == "extension.notificationDropped");
    assert_eq!(dropped.count(), 1);
    // A second later the next ones pass.
    run_for(Duration::from_secs(1)).await;
    rig.sidecar.say("tick", json!({"n": 99}));
    let more = run_until(Duration::from_secs(1), || async {
        notes(&recorder).len() == 21
    })
    .await;
    assert!(more);
}

#[tokio::test]
async fn params_over_64_kib_are_dropped() {
    let rig = Rig::new().await;
    wait_until(|| rig.running()).await;
    let recorder = Recorder::new(&rig.engine);
    rig.sidecar
        .say("big", json!({"text": "x".repeat(70 * 1024)}));
    rig.sidecar.say("small", json!({}));
    wait_until(|| !notes(&recorder).is_empty()).await;
    settle().await;
    let names: Vec<_> = notes(&recorder).into_iter().map(|n| n.1).collect();
    assert_eq!(names, ["small"]);
    assert!(
        codes(&rig)
            .await
            .contains(&"extension.notificationDropped".to_owned())
    );
}

#[tokio::test]
async fn progress_during_a_call_is_forwarded_and_the_call_answers() {
    let rig = Rig::new().await;
    wait_until(|| rig.running()).await;
    let recorder = Recorder::new(&rig.engine);
    rig.sidecar.reply("x.work", Reply::ProgressThenEcho);
    let answer = rig.call("x.work", json!({"a": 1})).await.unwrap();
    assert_eq!(answer, json!({"echo": {"a": 1}}));
    wait_until(|| !notes(&recorder).is_empty()).await;
    let got = notes(&recorder).remove(0);
    assert_eq!(got.1, "progress");
    assert_eq!(got.2["bytesDone"], 1);
}

#[tokio::test]
async fn a_request_of_the_sidecar_is_answered_method_not_found() {
    let rig = Rig::new().await;
    wait_until(|| rig.running()).await;
    let ask = json!({"jsonrpc": "2.0", "id": 9, "method": "x.ask", "params": {}});
    rig.sidecar.send(false, &ask.to_string());
    wait_until(|| rig.sidecar.lines().iter().any(|l| l["id"] == 9)).await;
    let answer = rig
        .sidecar
        .lines()
        .into_iter()
        .find(|l| l["id"] == 9)
        .unwrap();
    assert_eq!(answer["error"]["code"], -32601);
}

#[tokio::test]
async fn secrets_and_host_params_are_hidden_in_what_a_service_says() {
    const HOST: &str = "sentinel-host-param";
    let rig = Rig::with(|m| {
        m["configSchema"] = json!({"type": "object", "properties": {
            "apiKey": {"type": "string", "format": "secret"}}});
    })
    .await;
    rig.engine
        .set_extension_config(SVC, json!({"apiKey": SECRET}))
        .await
        .unwrap();
    wait_until(|| rig.sidecar.spawned() == 2 && rig.running()).await;
    let mut params = serde_json::Map::new();
    params.insert("clientId".into(), json!(HOST));
    rig.engine
        .set_extension_host_params(SVC, params)
        .await
        .unwrap();
    wait_until(|| !rig.sidecar.params_of("hostParamsChanged").is_empty()).await;
    assert_eq!(
        rig.sidecar.params_of("hostParamsChanged")[0]["hostParams"]["clientId"],
        HOST
    );

    let recorder = Recorder::new(&rig.engine);
    rig.sidecar
        .say("echoed", json!({"text": format!("{SECRET} and {HOST}")}));
    rig.sidecar.send(true, &format!("stderr {SECRET} {HOST}"));
    wait_until(|| !notes(&recorder).is_empty()).await;
    assert_eq!(notes(&recorder)[0].2["text"], "*** and ***");
    let mut text = String::new();
    for _ in 0..200 {
        let all = rig
            .engine
            .diagnostics(DiagnosticFilter::default())
            .await
            .unwrap();
        text = all
            .iter()
            .map(|d| d.message.clone())
            .collect::<Vec<_>>()
            .join("\n");
        if text.contains("stderr") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(text.contains("stderr *** ***"), "{text}");
    assert!(!text.contains(SECRET) && !text.contains(HOST));
}
