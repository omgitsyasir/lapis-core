//! `extension_processes`, and the warning about `service.events` names.

use std::time::Duration;

use lapis_domain::{DiagnosticFilter, ExtensionKind};
use serde_json::json;

use crate::DaemonState;
use crate::test_recorder::Recorder;
use crate::test_remote::run_until;
use crate::test_service::{Rig, SVC};
use crate::test_support::wait_until;

#[tokio::test]
async fn extension_processes_lists_each_process_with_its_state() {
    let rig = Rig::new().await;
    wait_until(|| rig.sidecar.spawned() == 1).await;
    wait_until(|| {
        rig.engine
            .shared()
            .services
            .daemon(SVC)
            .is_some_and(|d| d.state() == DaemonState::Running)
    })
    .await;
    let all = rig.engine.extension_processes().await.unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id, SVC);
    assert_eq!(all[0].kind, ExtensionKind::Service);
    assert_eq!(all[0].state, DaemonState::Running);
    assert_eq!(all[0].restarts, 0);
    assert_eq!(all[0].message, None);

    rig.engine.set_enabled(SVC, false).await.unwrap();
    assert!(rig.engine.extension_processes().await.unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_failed_process_is_listed_with_its_reason() {
    let rig = Rig::new().await;
    let recorder = Recorder::new(&rig.engine);
    for start in 1..=5 {
        run_until(Duration::from_secs(60), || async {
            rig.sidecar.spawned() == start
        })
        .await;
        rig.sidecar.crash();
    }
    run_until(Duration::from_secs(60), || async {
        recorder.reached(DaemonState::Failed)
    })
    .await;
    let all = rig.engine.extension_processes().await.unwrap();
    assert_eq!(all[0].state, DaemonState::Failed);
    assert_eq!(all[0].restarts, 4);
    let message = all[0].message.as_deref().unwrap();
    assert!(message.starts_with("extension.crashLoop"), "{message}");
}

#[tokio::test]
async fn names_of_events_that_are_not_sent_are_warned_of_once() {
    let rig = Rig::with(|m| {
        m["service"] = json!({"start": "open", "events": ["gameLaunched", "x.other"]});
    })
    .await;
    wait_until(|| rig.sidecar.spawned() == 1).await;
    rig.engine.set_enabled(SVC, false).await.unwrap();
    rig.engine.set_enabled(SVC, true).await.unwrap();
    wait_until(|| rig.sidecar.spawned() == 2).await;
    let all = rig
        .engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    let warned: Vec<_> = all
        .iter()
        .filter(|d| d.code == "extension.serviceEventIgnored")
        .collect();
    assert_eq!(warned.len(), 1);
    assert!(warned[0].message.contains("gameLaunched"));
}
