//! `extension_call` of a `Service`: what is passed on, what each failure becomes, and that
//! nothing a call carries is kept anywhere.

use std::fs;
use std::path::Path;
use std::time::Duration;

use lapis_domain::DiagnosticFilter;
use serde_json::{Value, json};

use crate::test_recorder::Recorder;
use crate::test_remote::{run_for, run_until};
use crate::test_service::{Reply, Rig, SECRET, SVC};
use crate::test_sidecar::install_depot;
use crate::test_support::wait_until;

const IN_PARAMS: &str = "sentinel-in-params";
const IN_RESULT: &str = "sentinel-in-result";
const IN_ERROR: &str = "sentinel-in-error-data";

async fn up() -> Rig {
    let rig = Rig::new().await;
    wait_until(|| rig.running()).await;
    rig
}

#[tokio::test]
async fn params_and_result_pass_unchanged_and_null_params_are_an_empty_object() {
    let rig = up().await;
    rig.sidecar.reply("x.echo", Reply::Echo);
    let params = json!({"a": [1, 2, {"b": null}], "text": "ü", "n": 1.5});
    let answer = rig.call("x.echo", params.clone()).await.unwrap();
    assert_eq!(answer, json!({"echo": params}));
    let answer = rig.call("x.echo", Value::Null).await.unwrap();
    assert_eq!(answer, json!({"echo": {}}));
    // Any method that is not the engine's, whatever it is called.
    rig.call("Initialize", json!({})).await.unwrap();
    rig.call("status", json!({})).await.unwrap();
}

#[tokio::test]
async fn the_engines_methods_and_bad_params_are_refused_with_nothing_sent() {
    let rig = up().await;
    let before = rig.sidecar.lines().len();
    let refused = [
        ("initialize", json!({})),
        ("shutdown", json!({})),
        ("$/cancel", json!({"id": 1})),
        ("x.ok", json!([1])),
        ("x.ok", json!("text")),
        ("", json!({})),
        ("bad\nname", json!({})),
    ];
    for (method, params) in refused {
        let error = rig.call(method, params).await.unwrap_err();
        assert_eq!(error.code, "extension.callNotAllowed", "{method}");
    }
    let long = "m".repeat(129);
    let error = rig.call(&long, json!({})).await.unwrap_err();
    assert_eq!(error.code, "extension.callNotAllowed");
    assert_eq!(rig.sidecar.lines().len(), before);
}

#[tokio::test]
async fn an_error_of_the_sidecar_is_call_failed_with_its_code_message_and_data() {
    let rig = up().await;
    let data = json!({"code": "example.busy", "retryable": true, "extra": [1]});
    rig.sidecar.reply(
        "x.busy",
        Reply::Error {
            code: -32000,
            message: "try later".into(),
            data: Some(data.clone()),
        },
    );
    let error = rig.call("x.busy", json!({})).await.unwrap_err();
    assert_eq!(error.code, "extension.callFailed");
    assert_eq!(error.message, "the extension answered example.busy");
    let expected = json!({"code": "example.busy", "message": "try later", "data": data});
    assert_eq!(error.data, Some(expected));
}

#[tokio::test]
async fn a_method_the_sidecar_lacks_is_call_failed_unsupported() {
    let rig = up().await;
    rig.sidecar.reply(
        "x.nothing",
        Reply::Error {
            code: -32601,
            message: "method not found".into(),
            data: None,
        },
    );
    let error = rig.call("x.nothing", json!({})).await.unwrap_err();
    assert_eq!(error.code, "extension.callFailed");
    assert_eq!(error.data.unwrap()["code"], "sidecar.unsupported");
}

#[tokio::test(start_paused = true)]
async fn no_answer_in_sixty_seconds_is_a_timeout_and_the_request_is_cancelled() {
    let rig = Rig::new().await;
    run_until(Duration::from_secs(120), || async { rig.running() }).await;
    rig.sidecar.reply("x.slow", Reply::Silent);
    let engine = rig.engine.clone();
    let call = tokio::spawn(async move { engine.extension_call(SVC, "x.slow", json!({})).await });
    run_for(Duration::from_secs(59)).await;
    assert!(!call.is_finished());
    run_for(Duration::from_secs(2)).await;
    let error = call.await.unwrap().unwrap_err();
    assert_eq!(error.code, "extension.callTimeout");

    let lines = rig.sidecar.lines();
    let sent = lines.iter().find(|l| l["method"] == "x.slow").unwrap();
    let cancel = lines.iter().find(|l| l["method"] == "$/cancel").unwrap();
    assert_eq!(cancel["params"]["id"], sent["id"]);
}

#[tokio::test]
async fn a_process_that_ends_during_a_call_is_not_running() {
    let rig = up().await;
    rig.sidecar.reply("x.slow", Reply::Silent);
    let engine = rig.engine.clone();
    let call = tokio::spawn(async move { engine.extension_call(SVC, "x.slow", json!({})).await });
    wait_until(|| rig.sidecar.methods().contains(&"x.slow".to_owned())).await;
    rig.sidecar.crash();
    let error = call.await.unwrap().unwrap_err();
    assert_eq!(error.code, "extension.notRunning");
}

#[tokio::test]
async fn unknown_disabled_and_other_kinds_are_refused_by_their_own_codes() {
    let rig = up().await;
    let engine = &rig.engine;
    let error = engine.extension_call("Nobody", "x.ok", json!({})).await;
    assert_eq!(error.unwrap_err().code, "extension.notFound");

    install_depot(&rig.bed);
    engine.reload().await.unwrap();
    let error = engine.extension_call("Depot", "x.ok", json!({})).await;
    assert_eq!(error.unwrap_err().code, "extension.callNotAllowed");

    engine.set_enabled(SVC, false).await.unwrap();
    let error = engine.extension_call(SVC, "x.ok", json!({})).await;
    assert_eq!(error.unwrap_err().code, "extension.disabled");
}

#[tokio::test]
async fn the_id_is_found_in_any_case() {
    let rig = up().await;
    rig.engine
        .extension_call("rELAY", "x.ok", json!({}))
        .await
        .unwrap();
    assert_eq!(rig.sidecar.spawned(), 1);
}

pub(crate) fn files_with(dir: &Path, needle: &str, found: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files_with(&path, needle, found);
        } else if fs::read(&path)
            .is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes()))
        {
            found.push(path.display().to_string());
        }
    }
}

#[tokio::test]
async fn params_results_and_error_data_are_kept_nowhere() {
    let rig = up().await;
    let recorder = Recorder::new(&rig.engine);
    rig.sidecar
        .reply("x.get", Reply::Result(json!({"value": IN_RESULT})));
    rig.sidecar.reply(
        "x.fail",
        Reply::Error {
            code: -32000,
            message: format!("failed with {IN_ERROR}"),
            data: Some(json!({"code": "example.bad", "detail": IN_ERROR})),
        },
    );
    let got = rig
        .call("x.get", json!({"secret": IN_PARAMS}))
        .await
        .unwrap();
    assert_eq!(got["value"], IN_RESULT);
    let error = rig
        .call("x.fail", json!({"secret": IN_PARAMS}))
        .await
        .unwrap_err();
    // The caller has it; nobody else does.
    assert_eq!(error.data.as_ref().unwrap()["data"]["detail"], IN_ERROR);
    assert!(!error.message.contains(IN_ERROR));
    let _ = rig.call("x.get", json!({"secret": IN_PARAMS})).await;
    crate::test_remote::settle().await;

    let all = rig
        .engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    let log = format!("{all:?}");
    let events = format!("{:?}", recorder.all());
    for sentinel in [IN_PARAMS, IN_RESULT, IN_ERROR] {
        assert!(!log.contains(sentinel), "{sentinel} in the log");
        assert!(!events.contains(sentinel), "{sentinel} in an event");
    }
    rig.engine.shutdown().await;
    let mut found = Vec::new();
    files_with(&rig.bed.path("data"), "sentinel-in-", &mut found);
    assert!(found.is_empty(), "{found:?}");
}

#[tokio::test]
async fn a_secret_or_host_param_echoed_in_an_error_is_hidden() {
    const HOST: &str = "sentinel-host-echo";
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
    let mut host = serde_json::Map::new();
    host.insert("clientId".into(), json!(HOST));
    rig.engine
        .set_extension_host_params(SVC, host)
        .await
        .unwrap();
    rig.sidecar.reply(
        "x.fail",
        Reply::Error {
            code: -32000,
            message: format!("bad {SECRET} and {HOST}"),
            data: Some(json!({"code": "example.bad", "echo": [SECRET, {"h": HOST}]})),
        },
    );
    let error = rig.call("x.fail", json!({})).await.unwrap_err();
    let shown = format!("{error:?}");
    assert!(!shown.contains(SECRET) && !shown.contains(HOST), "{shown}");
    let data = error.data.unwrap();
    assert_eq!(data["message"], "bad *** and ***");
    assert_eq!(data["data"]["echo"], json!(["***", {"h": "***"}]));

    // The host's params are not added to what a call carries.
    rig.sidecar.reply("x.echo", Reply::Echo);
    let answer = rig.call("x.echo", json!({"a": 1})).await.unwrap();
    assert_eq!(answer, json!({"echo": {"a": 1}}));
}
