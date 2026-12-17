//! The fixtures of the long-lived `Service` sidecar protocol (`protocol/v1/fixtures/sidecar/`):
//! `initialize/service*.json`, `service-call/`, `service-notifications/`, `service-events/` and
//! `service-requests/`. What the host sends is what its builders write for those params (a
//! call's params go out unchanged), and what the sidecar sends is read by the host's parser.
//! A request of the sidecar is answered with the lines `SidecarRequest` writes. Called from
//! `fixture_tests.rs`.

use serde_json::Value;

use crate::daemon_wire::{
    DaemonIncoming, SHUTDOWN_LINE, cancel_line, error_line, failure_line, notification_line,
    parse_daemon, request_line, result_line,
};
use crate::remote_wire::initialize_params_for;

/// The `initialize` fixture of a `Service`, which the `Remote` readers leave alone.
pub(crate) const INITIALIZE: &str = "initialize/service.json";
const INITIALIZE_LANGUAGE: &str = "initialize/service-language.json";
const FOLDERS: [&str; 5] = [
    "friends",
    "service-call",
    "service-notifications",
    "service-events",
    "service-requests",
];

/// Whether fixture `name` is an `initialize` of a `Service`.
pub(crate) fn is_initialize(name: &str) -> bool {
    name == INITIALIZE || name == INITIALIZE_LANGUAGE
}

/// Whether fixture `name` (`<folder>/<file>.json`) is one of these.
pub(crate) fn handles(name: &str) -> bool {
    is_initialize(name)
        || name
            .split('/')
            .next()
            .is_some_and(|folder| FOLDERS.contains(&folder))
}

fn text<'a>(params: &'a Value, member: &str) -> &'a str {
    params[member]
        .as_str()
        .unwrap_or_else(|| panic!("{member}"))
}

/// The line the host writes for the message `sent`.
fn built(sent: &Value) -> Vec<u8> {
    let method = sent["method"].as_str().unwrap();
    let params = &sent["params"];
    if let Some(id) = sent.get("id").and_then(Value::as_u64) {
        if method == "initialize" {
            assert!(
                params.get("remoteIds").is_none(),
                "a Service has no remoteIds"
            );
            let host = params["hostParams"].as_object().cloned().unwrap();
            let params = initialize_params_for(
                text(params, "kind"),
                text(params, "deviceId"),
                text(params, "engineVersion"),
                None,
                &host,
            );
            return request_line(id, method, &params);
        }
        return request_line(id, method, params);
    }
    match method {
        "$/cancel" => cancel_line(params["id"].as_u64().unwrap()),
        "shutdown" => SHUTDOWN_LINE.to_vec(),
        other => notification_line(other, params),
    }
}

/// Replays one fixture.
pub(crate) fn check(name: &str, fixture: &Value) {
    if name.starts_with("service-requests/") {
        return check_request(name, fixture);
    }
    if name.starts_with("service-events/") {
        check_event(name, fixture);
    }
    let mut last_id = 0;
    let mut sent_ids = Vec::new();
    for (n, step) in fixture["exchange"].as_array().unwrap().iter().enumerate() {
        let what = format!("{name} step {n}");
        if let Some(sent) = step.get("send") {
            let written: Value = serde_json::from_slice(&built(sent)).unwrap();
            assert_eq!(&written, sent, "{what}");
            if let Some(id) = sent.get("id").and_then(Value::as_u64) {
                assert!(id > last_id, "{what}: ids increase");
                last_id = id;
                sent_ids.push(id);
            }
            if sent["method"] == "initialize" {
                assert_eq!(sent["params"]["kind"], "Service", "{what}");
            }
        } else if let Some(expected) = step.get("expect") {
            match parse_daemon(expected.to_string().as_bytes())
                .unwrap_or_else(|e| panic!("{what}: {e}"))
            {
                DaemonIncoming::Response { id, outcome } => {
                    assert!(sent_ids.contains(&id), "{what}: no request {id}");
                    if let Err(failure) = outcome {
                        let named = expected["error"]["data"]["code"].as_str();
                        let want = match (named, failure.rpc_code) {
                            (Some(code), _) => code,
                            (None, -32601) => "sidecar.unsupported",
                            _ => "remote.failed",
                        };
                        assert_eq!(failure.code, want, "{what}");
                    }
                }
                DaemonIncoming::Notification { method, .. } => {
                    assert!(!method.is_empty(), "{what}");
                }
                DaemonIncoming::Request { .. } => panic!("{what}: a request from the sidecar"),
            }
        } else {
            assert_eq!(step["expectClosed"], true, "{what}");
        }
    }
}

/// `service-requests/`: the sidecar's request, then the line the engine answers with.
fn check_request(name: &str, fixture: &Value) {
    let steps = fixture["exchange"].as_array().unwrap();
    assert_eq!(steps.len(), 2, "{name}");
    let asked = &steps[0]["expect"];
    let DaemonIncoming::Request { id, method, params } =
        parse_daemon(asked.to_string().as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"))
    else {
        panic!("{name}: the first step is not a request of the sidecar");
    };
    assert_eq!(&id, &asked["id"], "{name}");
    assert_eq!(method, asked["method"].as_str().unwrap(), "{name}");
    assert_eq!(&params, &asked["params"], "{name}");
    assert!(params.is_object(), "{name}");

    let answer = &steps[1]["send"];
    let written = match (answer.get("result"), answer.get("error")) {
        (Some(result), None) => result_line(&id, result),
        (None, Some(error)) => {
            let data = error.get("data").and_then(|data| data.as_object());
            let message = error["message"].as_str().unwrap();
            match (error["code"].as_i64().unwrap(), data) {
                (-32000, Some(data)) => {
                    let mut rest = data.clone();
                    let code = rest.remove("code").unwrap();
                    let extra = (!rest.is_empty()).then_some(Value::Object(rest));
                    failure_line(&id, code.as_str().unwrap(), message, extra)
                }
                (code, None) => error_line(&id, code, message),
                other => panic!("{name}: {other:?}"),
            }
        }
        _ => panic!("{name}: an answer has a result or an error"),
    };
    let written: Value = serde_json::from_slice(&written).unwrap();
    assert_eq!(&written, answer, "{name}");
}

/// `service-events/`: a known event type, and every timestamp an integer ending in `Ms`.
fn check_event(name: &str, fixture: &Value) {
    let sent = &fixture["exchange"][0]["send"];
    assert_eq!(sent["method"], "event", "{name}");
    let kind = sent["params"]["type"].as_str().unwrap();
    // `eventsDropped` is sent to every service, whatever its `service.events` list.
    let known = lapis_domain::is_known_service_event(kind) || kind == "eventsDropped";
    assert!(known, "{name}: {kind}");
    assert!(
        name.ends_with(&format!("{}.json", kebab(kind))),
        "{name} shows {kind}"
    );
    let members = sent["params"].as_object().unwrap();
    for (member, value) in members {
        let looks_like_time = member.ends_with("At") || member.ends_with("Ms");
        assert!(
            !looks_like_time || member.ends_with("Ms"),
            "{name}: {member}"
        );
        if member.ends_with("Ms") {
            assert!(value.is_i64(), "{name}: {member} is an integer");
        }
    }
}

fn kebab(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

#[test]
fn every_service_fixture_is_what_the_host_writes_and_reads() {
    let all = crate::fixture_tests::fixtures();
    let mut seen = 0;
    for (name, fixture) in all.iter().filter(|(name, _)| handles(name)) {
        check(name, fixture);
        seen += 1;
    }
    assert!(seen >= 25, "{seen}");
}

#[test]
fn the_initialize_fixture_has_no_remote_ids_and_the_folders_exist() {
    let all = crate::fixture_tests::fixtures();
    let (_, initialize) = all.iter().find(|(name, _)| name == INITIALIZE).unwrap();
    let params = &initialize["exchange"][0]["send"]["params"];
    assert_eq!(params["kind"], "Service");
    assert!(params.get("remoteIds").is_none());
    for folder in FOLDERS {
        assert!(
            all.iter().any(|(name, _)| name.starts_with(folder)),
            "{folder}"
        );
    }
}

#[test]
fn the_fixtures_show_an_error_with_data_a_missing_method_progress_and_log() {
    let all = crate::fixture_tests::fixtures();
    let shown: String = all
        .iter()
        .filter(|(name, _)| handles(name))
        .map(|(_, fixture)| fixture.to_string())
        .collect();
    for needle in [
        "example.busy",
        "-32601",
        "\"progress\"",
        "\"log\"",
        "$/cancel",
    ] {
        assert!(shown.contains(needle), "{needle}");
    }
}

#[test]
fn no_service_fixture_names_a_vendor() {
    let all = crate::fixture_tests::fixtures();
    for (name, fixture) in all.iter().filter(|(name, _)| handles(name)) {
        let shown = fixture.to_string();
        for real in ["Steam", "Discord", "Google", "launcher"] {
            assert!(!shown.contains(real), "{name} mentions {real}");
        }
    }
}
