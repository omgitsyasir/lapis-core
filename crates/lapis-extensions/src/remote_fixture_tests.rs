//! The fixtures of the long-lived `Remote` sidecar protocol (`protocol/v1/fixtures/sidecar/`):
//! what the host sends is what its builders write for those params, and what the sidecar
//! sends is read by the host's readers. Called from `fixture_tests.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Map, Value};
use uuid::Uuid;

use crate::daemon_wire::{
    DaemonIncoming, SHUTDOWN_LINE, cancel_line, notification_line, parse_daemon, request_line,
};
use crate::remote_notes::{Note, read_note};
use crate::remote_wire::{
    ConfigureParams, HOST_PARAMS_CHANGED, RESERVED_PARAMS, UnlockParams, authorize_params,
    authorize_result, get_blob_params, get_blob_result, has_blobs_params, has_blobs_result,
    host_params_changed_params, initialize_params, initialize_result, pull_ops_params,
    pull_ops_result, push_ops_params, push_ops_result, put_blob_params, remote_params,
    status_result, test_result,
};

/// The folders of `fixtures/sidecar/` these tests read.
const FOLDERS: [&str; 16] = [
    "initialize",
    "configure",
    "forget",
    "authorize",
    "test",
    "unlock",
    "lock",
    "status",
    "pushOps",
    "pullOps",
    "hasBlobs",
    "putBlob",
    "getBlob",
    "remote-cancel",
    "shutdown",
    "remote-notifications",
];

/// Every method and notification of the protocol that some fixture must show.
const COVERED: [&str; 21] = [
    "initialize",
    "configure",
    "forget",
    "authorize",
    "test",
    "unlock",
    "lock",
    "status",
    "pushOps",
    "pullOps",
    "hasBlobs",
    "putBlob",
    "getBlob",
    "$/cancel",
    "shutdown",
    "hostParamsChanged",
    "authorized",
    "remoteChanged",
    "statusChanged",
    "progress",
    "log",
];

/// Whether fixture `name` (`<folder>/<file>.json`) is one of these.
pub(crate) fn handles(name: &str) -> bool {
    !crate::service_fixture_tests::is_initialize(name)
        && name
            .split('/')
            .next()
            .is_some_and(|folder| FOLDERS.contains(&folder))
}

fn text<'a>(params: &'a Value, member: &str) -> &'a str {
    params[member]
        .as_str()
        .unwrap_or_else(|| panic!("{member}"))
}

/// The members of `params` that are neither the call's own nor reserved: the host params.
fn host_members(params: &Value) -> Map<String, Value> {
    let all = params.as_object().cloned().unwrap_or_default();
    all.into_iter()
        .filter(|(name, _)| !RESERVED_PARAMS.contains(&name.as_str()))
        .collect()
}

/// What the host's builders write for the params of request `method`.
fn built_params(method: &str, params: &Value) -> Value {
    let remote = || text(params, "remoteId");
    match method {
        "initialize" => {
            let ids: Vec<String> = serde_json::from_value(params["remoteIds"].clone()).unwrap();
            let host = params["hostParams"].as_object().cloned().unwrap();
            initialize_params(
                text(params, "deviceId"),
                text(params, "engineVersion"),
                &ids,
                &host,
            )
        }
        "configure" => ConfigureParams {
            remote_id: remote().to_owned(),
            config: params["config"].clone(),
            secrets: serde_json::from_value(params["secrets"].clone()).unwrap(),
            host: host_members(params),
        }
        .to_value(),
        "authorize" => authorize_params(remote(), &host_members(params)),
        "forget" | "test" | "lock" | "status" => remote_params(remote()),
        "unlock" => UnlockParams {
            remote_id: remote().to_owned(),
            passphrase: text(params, "passphrase").to_owned(),
            create: params["create"].as_bool().unwrap(),
        }
        .to_value(),
        "pushOps" => {
            let batch = Uuid::parse_str(text(params, "batchId")).unwrap();
            let ops: Vec<Value> = serde_json::from_value(params["ops"].clone()).unwrap();
            push_ops_params(remote(), batch, &ops)
        }
        "pullOps" => {
            let limit = u32::try_from(params["limit"].as_u64().unwrap()).unwrap();
            pull_ops_params(remote(), params["cursor"].as_str(), limit)
        }
        "hasBlobs" => {
            let hashes: Vec<String> = serde_json::from_value(params["hashes"].clone()).unwrap();
            has_blobs_params(remote(), &hashes).unwrap()
        }
        "putBlob" => {
            let path = Path::new(text(params, "path"));
            put_blob_params(
                remote(),
                text(params, "hash"),
                params["sizeBytes"].as_u64().unwrap(),
                path,
            )
            .unwrap()
        }
        "getBlob" => get_blob_params(
            remote(),
            text(params, "hash"),
            Path::new(text(params, "path")),
        )
        .unwrap(),
        other => panic!("no builder for {other}"),
    }
}

/// The line the host writes for the message `sent`.
fn built(sent: &Value) -> Vec<u8> {
    let method = sent["method"].as_str().unwrap();
    let params = &sent["params"];
    if let Some(id) = sent.get("id").and_then(Value::as_u64) {
        return request_line(id, method, &built_params(method, params));
    }
    match method {
        "$/cancel" => cancel_line(params["id"].as_u64().unwrap()),
        "shutdown" => SHUTDOWN_LINE.to_vec(),
        HOST_PARAMS_CHANGED => {
            let host = params["hostParams"].as_object().cloned().unwrap();
            notification_line(method, &host_params_changed_params(&host))
        }
        other => panic!("no builder for {other}"),
    }
}

/// Reads a result as the host does for the request it answers.
fn read_result(request: &Value, result: &Value) -> Result<(), String> {
    let params = &request["params"];
    match request["method"].as_str().unwrap() {
        "initialize" => initialize_result(result).map(drop),
        "authorize" => authorize_result(result).map(drop),
        "test" => test_result(result).map(drop),
        "status" => status_result(result).map(drop),
        "pushOps" => push_ops_result(result).map(drop),
        "pullOps" => pull_ops_result(result).map(drop),
        "hasBlobs" => {
            let asked: Vec<String> = serde_json::from_value(params["hashes"].clone()).unwrap();
            let present = has_blobs_result(result, &asked)?;
            assert_eq!(present.len(), result["present"].as_array().unwrap().len());
            Ok(())
        }
        "getBlob" => get_blob_result(result).map(drop),
        _ if result.is_object() => Ok(()),
        other => Err(format!("{other}: the result is not an object")),
    }
}

/// Replays one fixture.
pub(crate) fn check(name: &str, fixture: &Value) {
    let mut requests: BTreeMap<u64, Value> = BTreeMap::new();
    let mut last_id = 0;
    for (n, step) in fixture["exchange"].as_array().unwrap().iter().enumerate() {
        let what = format!("{name} step {n}");
        if let Some(sent) = step.get("send") {
            let written: Value = serde_json::from_slice(&built(sent)).unwrap();
            assert_eq!(&written, sent, "{what}");
            if let Some(id) = sent.get("id").and_then(Value::as_u64) {
                assert!(id > last_id, "{what}: ids increase");
                last_id = id;
                requests.insert(id, sent.clone());
            }
        } else if let Some(expected) = step.get("expect") {
            match parse_daemon(expected.to_string().as_bytes())
                .unwrap_or_else(|e| panic!("{what}: {e}"))
            {
                DaemonIncoming::Response { id, outcome } => {
                    let request = requests
                        .get(&id)
                        .unwrap_or_else(|| panic!("{what}: no request {id}"));
                    match outcome {
                        Ok(result) => {
                            read_result(request, &result).unwrap_or_else(|e| panic!("{what}: {e}"))
                        }
                        Err(failure) => {
                            let named = &expected["error"]["data"]["code"];
                            assert_eq!(&Value::from(failure.code.clone()), named, "{what}");
                        }
                    }
                }
                DaemonIncoming::Notification { method, params } => {
                    let note =
                        read_note(&method, &params).unwrap_or_else(|e| panic!("{what}: {e}"));
                    assert!(
                        !matches!(note, Note::Other { .. }),
                        "{what}: {method} is not a known notification"
                    );
                }
                DaemonIncoming::Request { .. } => panic!("{what}: a request from the sidecar"),
            }
        } else {
            assert_eq!(step["expectClosed"], true, "{what}");
        }
    }
}

#[test]
fn every_remote_fixture_is_what_the_host_writes_and_reads() {
    let all = crate::fixture_tests::fixtures();
    let mut seen = 0;
    for (name, fixture) in &all {
        if handles(name) {
            check(name, fixture);
            seen += 1;
        }
    }
    assert!(seen >= FOLDERS.len(), "{seen}");
}

#[test]
fn every_method_and_notification_has_a_fixture() {
    let all = crate::fixture_tests::fixtures();
    let mut folders = BTreeSet::new();
    let mut shown = BTreeSet::new();
    for (name, fixture) in all.iter().filter(|(name, _)| handles(name)) {
        folders.insert(name.split('/').next().unwrap().to_owned());
        for step in fixture["exchange"].as_array().unwrap() {
            let message = step.get("send").or_else(|| step.get("expect"));
            if let Some(method) = message
                .and_then(|m| m.get("method"))
                .and_then(Value::as_str)
            {
                shown.insert(method.to_owned());
            }
        }
    }
    for method in COVERED {
        assert!(shown.contains(method), "no fixture shows {method}");
    }
    for folder in FOLDERS {
        assert!(folders.contains(folder), "no fixture in {folder}");
    }
}

#[test]
fn no_remote_fixture_names_a_vendor() {
    let all = crate::fixture_tests::fixtures();
    for (name, fixture) in all.iter().filter(|(name, _)| handles(name)) {
        let shown = fixture.to_string();
        for real in ["Steam", "Discord", "Google", "launcher"] {
            assert!(!shown.contains(real), "{name} mentions {real}");
        }
    }
}
