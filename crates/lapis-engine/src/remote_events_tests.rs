use std::time::Duration;

use lapis_domain::{DiagnosticFilter, RemoteState};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::*;
use crate::test_remote::{EXT, Rig};
use crate::test_support::until;

fn line(method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string()
}

async fn codes(rig: &Rig) -> Vec<String> {
    let all = rig.engine.diagnostics(DiagnosticFilter::default()).await;
    all.unwrap().into_iter().map(|d| d.code).collect()
}

#[test]
fn the_limit_admits_twenty_a_second_and_reports_a_drop_once() {
    let limits = NoteLimits::default();
    let start = Instant::now();
    for _ in 0..20 {
        assert_eq!(limits.admit(EXT, 10, start), Admit::Yes);
    }
    assert_eq!(limits.admit(EXT, 10, start), Admit::No { report: true });
    assert_eq!(limits.admit(EXT, 10, start), Admit::No { report: false });
    let later = start + Duration::from_millis(1001);
    assert_eq!(limits.admit(EXT, 10, later), Admit::Yes);
}

#[test]
fn the_limit_counts_bytes_and_each_extension_apart() {
    let limits = NoteLimits::default();
    let now = Instant::now();
    assert_eq!(limits.admit("A", 64 * 1024, now), Admit::Yes);
    assert_eq!(limits.admit("A", 1, now), Admit::No { report: true });
    assert_eq!(limits.admit("B", 1, now), Admit::Yes);
    assert_eq!(
        limits.admit("A", 64 * 1024 + 1, now + Duration::from_secs(2)),
        Admit::No { report: true }
    );
}

#[tokio::test]
async fn a_status_change_updates_the_instance_and_is_announced() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    let mut events = rig.engine.subscribe();

    let status = json!({"remoteId": id, "state": "authRequired", "code": "remote.auth-required",
        "action": "authorize", "message": "sign in again"});
    rig.sidecar.say(&line("statusChanged", status));

    let seen = until(&mut events, |e| matches!(e, EngineEvent::RemotesChanged)).await;
    let sync = seen.iter().find_map(|e| match e {
        EngineEvent::SyncStateChanged {
            state,
            remote_id,
            error,
            ..
        } => Some((state, remote_id, error)),
        _ => None,
    });
    let (state, remote, error) = sync.expect("no syncStateChanged");
    assert_eq!(
        (*state, remote.as_deref()),
        (SyncEventState::AuthRequired, Some(id.as_str()))
    );
    assert_eq!(error.as_ref().unwrap().code, "remote.auth-required");
    let dto = rig.engine.remotes().await.unwrap().remove(0);
    assert_eq!(dto.status.state, RemoteState::AuthRequired);
    assert_eq!(dto.status.message.as_deref(), Some("sign in again"));
}

#[tokio::test]
async fn authorized_refreshes_the_status_and_is_forwarded() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    let mut events = rig.engine.subscribe();
    rig.sidecar.store.state().status.insert(
        id.clone(),
        json!({"state": "locked", "code": "remote.locked"}),
    );

    rig.sidecar
        .say(&line("authorized", json!({"remoteId": id, "ok": true})));

    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::ExtensionNotification { .. })
    })
    .await;
    let Some(EngineEvent::ExtensionNotification {
        id: ext,
        method,
        params,
    }) = seen.last()
    else {
        panic!("no notification");
    };
    assert_eq!((ext.as_str(), method.as_str()), (EXT, "authorized"));
    assert_eq!(params["ok"], true);
    assert_eq!(
        rig.engine.remotes().await.unwrap()[0].status.state,
        RemoteState::Locked
    );
}

#[tokio::test]
async fn an_unknown_notification_is_forwarded_and_another_extensions_instance_is_ignored() {
    let rig = Rig::new().await;
    rig.add("a").await;
    let mut events = rig.engine.subscribe();

    rig.sidecar.say(&line(
        "statusChanged",
        json!({"remoteId": "not-mine", "state": "error"}),
    ));
    rig.sidecar.say(&line("x.hello", json!({"n": 1})));

    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::ExtensionNotification { .. })
    })
    .await;
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, EngineEvent::SyncStateChanged { .. }))
    );
    let Some(EngineEvent::ExtensionNotification { method, params, .. }) = seen.last() else {
        panic!("no notification");
    };
    assert_eq!((method.as_str(), params), ("x.hello", &json!({"n": 1})));
    assert_eq!(
        rig.engine.remotes().await.unwrap()[0].status.state,
        RemoteState::Ok
    );
}

#[tokio::test]
async fn a_flood_of_notifications_is_cut_and_reported_once() {
    let rig = Rig::new().await;
    rig.add("a").await;
    let mut events = rig.engine.subscribe();
    for n in 0..40 {
        rig.sidecar.say(&line("x.flood", json!({"n": n})));
    }
    rig.sidecar.say(&line("x.after", json!({})));

    let seen = until(&mut events, |e| matches!(e, EngineEvent::Diagnostic { diagnostic } if diagnostic.code == "extension.notificationDropped")).await;
    let forwarded = seen
        .iter()
        .filter(|e| matches!(e, EngineEvent::ExtensionNotification { .. }))
        .count();
    assert!(forwarded <= 20, "{forwarded}");
    let dropped = codes(&rig)
        .await
        .iter()
        .filter(|c| *c == "extension.notificationDropped")
        .count();
    assert_eq!(dropped, 1);
}

#[tokio::test]
async fn stderr_goes_to_the_log_with_the_extension_and_without_host_params() {
    let rig = Rig::new().await;
    rig.add("a").await;
    let params = json!({"k": "sentinel-host-value"});
    rig.engine
        .set_extension_host_params(EXT, params.as_object().unwrap().clone())
        .await
        .unwrap();

    rig.sidecar.say_err("hello sentinel-host-value");
    rig.sidecar.say_err(&"e".repeat(9000));

    let engine = rig.engine.clone();
    let logged = || async {
        let all = engine
            .diagnostics(DiagnosticFilter::default())
            .await
            .unwrap();
        all.into_iter()
            .filter(|d| d.code == "extension.log")
            .collect::<Vec<_>>()
    };
    for _ in 0..200 {
        if logged().await.len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let entries = logged().await;
    assert_eq!(entries.len(), 2);
    let first = entries
        .iter()
        .find(|d| d.message.contains("hello"))
        .unwrap();
    assert_eq!(first.message, "Vault: hello ***");
    assert!(entries.iter().all(|d| d.message.len() <= 2100));
}

async fn everything_said(
    rig: &Rig,
    events: &mut tokio::sync::broadcast::Receiver<EngineEvent>,
) -> String {
    let all = rig
        .engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    let mut said = format!("{all:?}");
    while let Ok(event) = events.try_recv() {
        said.push_str(&format!("{event:?}"));
    }
    said
}

#[tokio::test]
async fn an_instance_secret_on_stderr_or_in_a_log_note_never_reaches_the_log() {
    use crate::test_remote::SECRET;
    let rig = Rig::new().await;
    rig.add("a").await;
    let mut events = rig.engine.subscribe();

    rig.sidecar.say_err(&format!("token is {SECRET}"));
    rig.sidecar
        .say(&line("log", json!({"line": format!("again {SECRET}")})));

    let engine = rig.engine.clone();
    for _ in 0..200 {
        let all = engine.diagnostics(DiagnosticFilter::default()).await;
        let logged = all
            .unwrap()
            .iter()
            .filter(|d| d.code == "extension.log")
            .count();
        if logged == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let said = everything_said(&rig, &mut events).await;
    assert!(
        said.contains("token is ***") && said.contains("again ***"),
        "{said}"
    );
    assert!(!said.contains(SECRET), "{said}");
}

#[tokio::test]
async fn a_secret_echoed_in_a_notification_or_authorized_is_hidden() {
    use crate::test_remote::SECRET;
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    let mut events = rig.engine.subscribe();

    let params = json!({"remoteId": id, "ok": true, "echo": {"deep": [format!("x {SECRET}")]}});
    rig.sidecar.say(&line("authorized", params));
    rig.sidecar.say(&line(
        "x.echo",
        json!({"msg": format!("{SECRET}!"), "n": 1}),
    ));

    let count = std::cell::Cell::new(0);
    let seen = until(&mut events, |e| {
        if matches!(e, EngineEvent::ExtensionNotification { .. }) {
            count.set(count.get() + 1);
        }
        count.get() == 2
    })
    .await;
    assert!(!format!("{seen:?}").contains(SECRET), "{seen:?}");
    assert!(format!("{seen:?}").contains("***"));
}

#[tokio::test]
async fn notifications_are_published_in_the_order_the_sidecar_sent_them() {
    let rig = Rig::new().await;
    rig.add("a").await;
    let mut events = rig.engine.subscribe();
    for n in 0..15 {
        rig.sidecar.say(&line("x.seq", json!({"n": n})));
    }
    let seen = std::cell::Cell::new(0);
    let all = until(&mut events, |e| {
        if matches!(e, EngineEvent::ExtensionNotification { .. }) {
            seen.set(seen.get() + 1);
        }
        seen.get() == 15
    })
    .await;
    let order: Vec<i64> = all
        .iter()
        .filter_map(|e| match e {
            EngineEvent::ExtensionNotification { params, .. } => params["n"].as_i64(),
            _ => None,
        })
        .collect();
    assert_eq!(order, (0..15).collect::<Vec<_>>());
}
