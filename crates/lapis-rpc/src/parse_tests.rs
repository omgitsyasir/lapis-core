use lapis_ipc_types::PlatformParams;
use serde_json::{Value, json};

use super::*;

fn of(line: &str) -> Incoming {
    parse(line.as_bytes())
}

fn call(method: &str, params: Value) -> Result<ClientMessage, ErrorKind> {
    let line = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    of(&line.to_string()).message
}

#[test]
fn ids_of_every_allowed_type_are_kept() {
    for id in [json!("a"), json!(3), json!(null)] {
        let line = json!({"jsonrpc": "2.0", "id": id, "method": "saveFlush",
            "params": {"platform": "steam"}});
        let incoming = of(&format!("{line}\r"));
        assert_eq!(incoming.id, Some(id));
        assert!(incoming.message.is_ok());
    }
    let silent = of(r#"{"jsonrpc":"2.0","method":"nothing"}"#);
    assert_eq!(silent.id, None);
    assert_eq!(silent.message, Err(ErrorKind::MethodNotFound));
}

#[test]
fn what_is_not_a_request_is_named_so() {
    let unreadable = |line: &str, error| {
        let incoming = of(line);
        assert_eq!(incoming.id, Some(Value::Null), "{line:.60}");
        assert_eq!(incoming.message, Err(error), "{line:.60}");
    };
    unreadable("", ErrorKind::Parse);
    unreadable("{", ErrorKind::Parse);
    unreadable("1e999999", ErrorKind::Parse);
    unreadable("[]", ErrorKind::InvalidRequest);
    unreadable("7", ErrorKind::InvalidRequest);
    unreadable(r#"{"id":{}}"#, ErrorKind::InvalidRequest);
    unreadable(r#"{"method":"hello"}"#, ErrorKind::InvalidRequest);
    unreadable(
        r#"{"jsonrpc":"1.0","method":"x"}"#,
        ErrorKind::InvalidRequest,
    );
    unreadable(&"[".repeat(10_000), ErrorKind::Parse);
    assert_eq!(parse(b"\xff\xfe").message, Err(ErrorKind::Parse));
}

#[test]
fn platforms_are_lowered_and_checked() {
    let flush = |platform: Value| call("saveFlush", json!({"platform": platform, "more": 1}));
    let lowered = ClientMessage::SaveFlush(PlatformParams {
        platform: "gog-2".into(),
    });
    assert_eq!(flush(json!("GOG-2")), Ok(lowered));
    let long = "a".repeat(33);
    let bad = [
        json!(""),
        json!("a_b"),
        json!("é"),
        json!(long),
        json!(1),
        json!(null),
    ];
    for bad in bad {
        assert_eq!(flush(bad.clone()), Err(ErrorKind::InvalidParams), "{bad}");
    }
    let positional = call("saveFlush", json!(["steam"]));
    assert_eq!(positional, Err(ErrorKind::InvalidParams));
}

#[test]
fn rich_presence_is_bounded() {
    let presence = |status: String, fields: Value| {
        call(
            "richPresence",
            json!({"platform": "steam", "status": status, "fields": fields}),
        )
    };
    let fields = |count: usize, key: usize, value: usize| -> Value {
        let entry = |i| (format!("{i:0key$}"), Value::from("v".repeat(value)));
        Value::Object((0..count).map(entry).collect())
    };
    assert!(presence("s".repeat(256), fields(20, 64, 256)).is_ok());
    for bad in [
        presence("s".repeat(257), fields(0, 1, 1)),
        presence(String::new(), fields(21, 2, 1)),
        presence(String::new(), fields(1, 65, 1)),
        presence(String::new(), fields(1, 1, 257)),
        presence(String::new(), json!({"a": 1})),
    ] {
        assert_eq!(bad, Err(ErrorKind::InvalidParams));
    }
}

#[test]
fn counts_fit_32_bits() {
    let report = |current: Value| {
        call(
            "achievementUnlocked",
            json!({"platform": "steam", "apiName": "A", "current": current, "max": 2}),
        )
    };
    assert!(report(json!(1)).is_ok());
    for bad in [json!(-1), json!(1.5), json!(4_294_967_296_u64), json!("1")] {
        assert_eq!(report(bad), Err(ErrorKind::InvalidParams));
    }
}

#[test]
fn a_token_does_not_show() {
    let message = call("hello", json!({"token": "very-secret"})).unwrap();
    assert!(!format!("{message:?}").contains("very-secret"));
}
