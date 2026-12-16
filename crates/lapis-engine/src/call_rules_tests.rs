use lapis_extensions::DaemonKind;
use serde_json::{Value, json};

use super::*;

fn service(method: &str, params: Value) -> Result<CallTarget, CallRefusal> {
    check_call(DaemonKind::Service, method, &params)
}

fn remote(method: &str, params: Value) -> Result<CallTarget, CallRefusal> {
    check_call(DaemonKind::Remote, method, &params)
}

fn named(id: &str) -> Result<CallTarget, CallRefusal> {
    Ok(CallTarget::Remote {
        remote_id: Some(id.to_owned()),
    })
}

#[test]
fn a_service_takes_any_method_but_the_engines() {
    assert_eq!(service("x.ping", json!({"a": 1})), Ok(CallTarget::Service));
    assert_eq!(service("anything", Value::Null), Ok(CallTarget::Service));
    assert_eq!(service("status", json!({})), Ok(CallTarget::Service));
    for method in ["initialize", "shutdown", "$/cancel", "$/x"] {
        assert!(matches!(
            service(method, json!({})),
            Err(CallRefusal::NotAllowed(_))
        ));
    }
    // Case matters: these are other names.
    assert_eq!(service("Initialize", json!({})), Ok(CallTarget::Service));
    assert_eq!(service("shutdown ", json!({})), Ok(CallTarget::Service));
}

#[test]
fn a_remote_takes_its_five_methods_with_a_remote_id() {
    for method in ["authorize", "test", "unlock", "lock", "status"] {
        assert_eq!(remote(method, json!({"remoteId": "r1"})), named("r1"));
        assert_eq!(remote(method, json!({})), Err(CallRefusal::MissingRemoteId));
        assert_eq!(
            remote(method, Value::Null),
            Err(CallRefusal::MissingRemoteId)
        );
        assert_eq!(
            remote(method, json!({"remoteId": 7})),
            Err(CallRefusal::MissingRemoteId)
        );
    }
}

#[test]
fn a_remote_takes_x_methods_with_an_optional_remote_id() {
    assert_eq!(
        remote("x.refresh", json!({})),
        Ok(CallTarget::Remote { remote_id: None })
    );
    assert_eq!(
        remote("x.refresh", Value::Null),
        Ok(CallTarget::Remote { remote_id: None })
    );
    assert_eq!(remote("x.refresh", json!({"remoteId": "r1"})), named("r1"));
    assert!(matches!(
        remote("x.refresh", json!({"remoteId": 3})),
        Err(CallRefusal::NotAllowed(_))
    ));
    assert!(matches!(
        remote("x.", json!({})),
        Err(CallRefusal::NotAllowed(_))
    ));
}

#[test]
fn every_other_method_of_a_remote_is_the_engines() {
    let all = [
        "initialize",
        "configure",
        "forget",
        "pushOps",
        "pullOps",
        "hasBlobs",
        "putBlob",
        "getBlob",
        "shutdown",
        "compact",
        "other",
        "X.ping",
        "$/cancel",
    ];
    for method in all {
        let refused = remote(method, json!({"remoteId": "r1"}));
        assert!(
            matches!(refused, Err(CallRefusal::NotAllowed(_))),
            "{method}"
        );
    }
}

#[test]
fn names_and_params_are_checked_for_both_kinds() {
    let long = "a".repeat(129);
    let limit = "a".repeat(128);
    for kind in [DaemonKind::Service, DaemonKind::Remote] {
        let check = |m: &str, p: Value| check_call(kind, m, &p);
        assert!(check("", json!({})).is_err());
        assert!(check(&long, json!({})).is_err());
        assert!(check("bad\nname", json!({})).is_err());
        assert!(check("bad\u{7f}name", json!({})).is_err());
        assert!(check("x.ok", json!([])).is_err());
        assert!(check("x.ok", json!("text")).is_err());
        assert!(check("x.ok", json!(1)).is_err());
    }
    assert_eq!(service(&limit, json!({})), Ok(CallTarget::Service));
}
