use serde_json::{Value, json};

use super::*;

fn text(line: &[u8]) -> Value {
    assert_eq!(line.last(), Some(&b'\n'));
    serde_json::from_slice(line).unwrap()
}

fn parsed(value: Value) -> Result<DaemonIncoming, String> {
    parse_daemon(value.to_string().as_bytes())
}

#[test]
fn the_builders_write_the_documented_lines() {
    assert_eq!(
        text(&request_line(
            14,
            "pullOps",
            &json!({"remoteId": "r", "cursor": null, "limit": 2000})
        )),
        json!({"jsonrpc": "2.0", "id": 14, "method": "pullOps",
               "params": {"remoteId": "r", "cursor": null, "limit": 2000}})
    );
    assert_eq!(
        text(&cancel_line(7)),
        json!({"jsonrpc": "2.0", "method": "$/cancel", "params": {"id": 7}})
    );
    assert_eq!(
        text(SHUTDOWN_LINE),
        json!({"jsonrpc": "2.0", "method": "shutdown"})
    );
    assert_eq!(
        text(&notification_line(
            "hostParamsChanged",
            &json!({"hostParams": {}})
        )),
        json!({"jsonrpc": "2.0", "method": "hostParamsChanged", "params": {"hostParams": {}}})
    );
    assert_eq!(
        text(&error_line(
            &json!("abc"),
            METHOD_NOT_FOUND,
            "method not found"
        )),
        json!({"jsonrpc": "2.0", "id": "abc", "error": {"code": -32601, "message": "method not found"}})
    );
}

#[test]
fn a_result_a_notification_and_a_request_are_told_apart() {
    let result = parsed(json!({"jsonrpc": "2.0", "id": 3, "result": {"ok": true}})).unwrap();
    assert_eq!(
        result,
        DaemonIncoming::Response {
            id: 3,
            outcome: Ok(json!({"ok": true}))
        }
    );

    let note = parsed(json!({"jsonrpc": "2.0", "method": "log", "params": {"line": "x"}})).unwrap();
    assert_eq!(
        note,
        DaemonIncoming::Notification {
            method: "log".into(),
            params: json!({"line": "x"})
        }
    );
    let bare = parsed(json!({"jsonrpc": "2.0", "method": "remoteChanged"})).unwrap();
    assert_eq!(
        bare,
        DaemonIncoming::Notification {
            method: "remoteChanged".into(),
            params: Value::Null
        }
    );

    let request = parsed(json!({"jsonrpc": "2.0", "id": "q", "method": "x.ask"})).unwrap();
    assert_eq!(
        request,
        DaemonIncoming::Request {
            id: json!("q"),
            method: "x.ask".into(),
            params: Value::Null
        }
    );
}

#[test]
fn an_error_response_reads_its_code_retryable_and_data() {
    let incoming = parsed(json!({"jsonrpc": "2.0", "id": 4, "error": {
        "code": -32000, "message": "bad", "data": {"code": "remote.invalid-config",
        "retryable": true, "paths": ["/bucket", 5, "/key"]}}}))
    .unwrap();
    let DaemonIncoming::Response {
        id: 4,
        outcome: Err(failure),
    } = incoming
    else {
        panic!("{incoming:?}");
    };
    assert_eq!(failure.code, "remote.invalid-config");
    assert!(failure.retryable);
    assert_eq!(failure.message, "bad");
    assert_eq!(failure.paths(), ["/bucket", "/key"]);
}

fn failure_of(error: Value) -> CallFailure {
    match parsed(json!({"jsonrpc": "2.0", "id": 1, "error": error})).unwrap() {
        DaemonIncoming::Response {
            outcome: Err(failure),
            ..
        } => failure,
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_error_without_a_valid_code_gets_a_default() {
    let plain = failure_of(json!({"code": -32000, "message": "m"}));
    assert_eq!(
        (plain.code.as_str(), plain.retryable),
        ("remote.failed", false)
    );

    let unsupported = failure_of(json!({"code": -32601, "message": "m"}));
    assert_eq!(unsupported.code, "sidecar.unsupported");

    let bad = failure_of(json!({"code": -32000, "message": "m", "data": {"code": "Not Valid"}}));
    assert_eq!(bad.code, "remote.failed");

    let loose = failure_of(json!({"message": 5, "data": 7}));
    assert_eq!(
        (loose.rpc_code, loose.message.as_str(), loose.code.as_str()),
        (-32000, "", "remote.failed")
    );
    assert!(loose.paths().is_empty());
}

#[test]
fn a_long_message_is_cut_and_a_huge_data_is_dropped() {
    let failure = failure_of(json!({"code": -32000, "message": "é".repeat(9000),
        "data": {"code": "a.b", "big": "x".repeat(70_000)}}));
    assert_eq!(failure.message.len(), 8192);
    assert_eq!(failure.data, Value::Null);
    assert_eq!(failure.code, "remote.failed");
}

#[test]
fn what_breaks_the_protocol_is_an_error_not_a_panic() {
    let broken: [&[u8]; 12] = [
        b"",
        b"not json",
        b"[1]",
        b"42",
        br#"{"id":1,"result":{}}"#,
        br#"{"jsonrpc":"1.0","id":1,"result":{}}"#,
        br#"{"jsonrpc":"2.0","method":7}"#,
        br#"{"jsonrpc":"2.0","result":{}}"#,
        br#"{"jsonrpc":"2.0","id":-1,"result":{}}"#,
        br#"{"jsonrpc":"2.0","id":"1","result":{}}"#,
        br#"{"jsonrpc":"2.0","id":1}"#,
        br#"{"jsonrpc":"2.0","id":1,"result":{},"error":{}}"#,
    ];
    for line in broken {
        assert!(
            parse_daemon(line).is_err(),
            "{}",
            String::from_utf8_lossy(line)
        );
    }
    assert!(parse_daemon(br#"{"jsonrpc":"2.0","id":1,"error":3}"#).is_err());
    assert!(parse_daemon(&[0xff, 0xfe, b'{']).is_err());
}

#[test]
fn a_request_keeps_its_params_and_the_answer_lines_have_the_documented_shape() {
    let request = parsed(json!({"jsonrpc": "2.0", "id": 5, "method": "getGame",
        "params": {"gameId": "g"}}))
    .unwrap();
    assert_eq!(
        request,
        DaemonIncoming::Request {
            id: json!(5),
            method: "getGame".into(),
            params: json!({"gameId": "g"})
        }
    );

    assert_eq!(
        text(&result_line(&json!("a"), &json!({"x": 1}))),
        json!({"jsonrpc": "2.0", "id": "a", "result": {"x": 1}})
    );
    let failure = text(&failure_line(
        &json!(2),
        "game.notFound",
        "no game",
        Some(json!({"gameId": "g"})),
    ));
    assert_eq!(failure["error"]["code"], -32000);
    assert_eq!(
        failure["error"]["data"],
        json!({"code": "game.notFound", "gameId": "g"})
    );
    // The shape `CallFailure` reads (it takes lower-case codes, as sidecars write them).
    let failure = text(&failure_line(&json!(2), "example.busy", "no game", None));
    let read = CallFailure::read(&failure["error"]).unwrap();
    assert_eq!(read.code, "example.busy");
    assert_eq!(read.message, "no game");
}
