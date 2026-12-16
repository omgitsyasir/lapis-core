use std::fs;
use std::sync::Arc;

use serde_json::json;

use crate::sync_transport::{ProgressFn, SyncTransport, TransportState};
use crate::test_remote::{EXT, Rig, SECRET};
use crate::test_remote_store::GetBlob;

const HASH: &str = "aa";

fn transport(rig: &Rig, id: &str) -> Arc<dyn SyncTransport> {
    rig.engine.shared().sync.transport(id).unwrap()
}

fn silent() -> ProgressFn {
    Arc::new(|_, _| {})
}

#[tokio::test]
async fn an_unknown_instance_is_configured_again_and_the_call_retried_once() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    rig.sidecar
        .store
        .fail("pullOps", "remote.unknown-instance", "forgotten");

    let report = rig.engine.sync_now(Some(&id)).await.unwrap();

    assert!(report.remotes[0].error.is_none());
    assert_eq!(rig.sidecar.store.requests_of("configure").len(), 2);
    assert_eq!(rig.sidecar.store.requests_of("pullOps").len(), 2);
}

#[tokio::test]
async fn an_expired_cursor_pulls_again_from_the_start() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    rig.engine.sync_now(Some(&id)).await.unwrap();
    rig.sidecar
        .store
        .fail("pullOps", "remote.cursor-expired", "too old");
    rig.engine.sync_now(Some(&id)).await.unwrap();

    let cursors: Vec<_> = rig
        .sidecar
        .store
        .requests_of("pullOps")
        .iter()
        .map(|p| p["cursor"].clone())
        .collect();
    assert_eq!(cursors, [json!(null), json!("0"), json!(null)]);
}

#[tokio::test]
async fn a_blob_over_the_limit_is_refused_without_a_call() {
    let rig = Rig::with(|m| m["remote"]["maxBlobBytes"] = json!(4)).await;
    let id = rig.add("a").await.remote_id;
    let path = rig.bed.path("blob");
    fs::write(&path, "123456").unwrap();

    let error = transport(&rig, &id)
        .put_blob(HASH.into(), 6, path)
        .await
        .unwrap_err();

    assert_eq!(
        (error.code.as_str(), error.retryable),
        ("remote.too-large", false)
    );
    assert!(rig.sidecar.store.requests_of("putBlob").is_empty());
}

#[tokio::test]
async fn an_upload_goes_through_up_and_leaves_nothing_behind() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    let path = rig.bed.path("blob");
    fs::write(&path, "bytes").unwrap();
    let t = transport(&rig, &id);

    t.put_blob(HASH.into(), 5, path).await.unwrap();

    let sent = rig.sidecar.store.requests_of("putBlob").remove(0);
    let staged = sent["path"].as_str().unwrap().replace('\\', "/");
    assert!(
        staged.ends_with(&format!(".lapis/staging/{id}/up/{HASH}")),
        "{staged}"
    );
    assert!(!std::path::Path::new(&staged).exists());
    assert_eq!(rig.sidecar.store.state().blobs[HASH], b"bytes");
    let held = t.has_blobs(vec![HASH.into(), "bb".into()]).await.unwrap();
    assert_eq!(held.into_iter().collect::<Vec<_>>(), [HASH]);
}

#[tokio::test]
async fn a_download_is_moved_out_of_down_and_a_link_or_oversize_file_is_refused() {
    let rig = Rig::with(|m| m["remote"]["maxBlobBytes"] = json!(4)).await;
    let id = rig.add("a").await.remote_id;
    rig.sidecar
        .store
        .state()
        .blobs
        .insert(HASH.into(), b"1234".to_vec());
    let t = transport(&rig, &id);
    let dest = rig.bed.path("dest");

    t.get_blob(HASH.into(), dest.clone(), silent())
        .await
        .unwrap();
    assert_eq!(fs::read(&dest).unwrap(), b"1234");

    let down = rig.bed.path(&format!(
        "data/extension-data/vault/.lapis/staging/{id}/down"
    ));
    for mode in [GetBlob::Oversize(5), GetBlob::Directory] {
        rig.sidecar.store.state().get_blob = mode;
        let other = rig.bed.path("other");
        let error = t
            .get_blob(HASH.into(), other.clone(), silent())
            .await
            .unwrap_err();
        assert_eq!(error.code, "remote.failed");
        assert!(!other.exists());
        assert_eq!(fs::read_dir(&down).unwrap().count(), 0);
    }

    rig.sidecar.store.state().blobs.remove(HASH);
    let error = t.get_blob(HASH.into(), dest, silent()).await.unwrap_err();
    assert_eq!(
        (error.code.as_str(), error.retryable),
        ("remote.blob-unavailable", true)
    );
}

#[tokio::test]
async fn has_blobs_asks_in_chunks_of_a_thousand() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    let hashes: Vec<String> = (0..2500).map(|n| format!("{n:064x}")).collect();
    transport(&rig, &id).has_blobs(hashes).await.unwrap();
    let sizes: Vec<_> = rig
        .sidecar
        .store
        .requests_of("hasBlobs")
        .iter()
        .map(|p| p["hashes"].as_array().unwrap().len())
        .collect();
    assert_eq!(sizes, [1000, 1000, 500]);
}

#[tokio::test]
async fn the_sidecars_state_maps_and_a_stopped_extension_is_not_running() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    let t = transport(&rig, &id);
    rig.sidecar.store.state().status.insert(
        id.clone(),
        json!({"state": "locked", "code": "remote.locked", "action": "unlock"}),
    );
    let status = t.status().await.unwrap();
    assert_eq!(
        (status.state, status.code.as_deref()),
        (TransportState::Locked, Some("remote.locked"))
    );
    assert_eq!(
        rig.engine.remotes().await.unwrap()[0]
            .status
            .code
            .as_deref(),
        Some("remote.locked")
    );

    rig.engine.set_enabled(EXT, false).await.unwrap();
    let error = t.pull(None, 10).await.unwrap_err();
    assert_eq!(
        (error.code.as_str(), error.retryable),
        ("extension.notRunning", true)
    );
}

#[tokio::test]
async fn what_a_sidecar_echoes_is_hidden_in_errors_and_events() {
    let rig = Rig::new().await;
    let id = rig.add("a").await.remote_id;
    let mut events = rig.engine.subscribe();
    let echo = format!("denied for {SECRET} and {}", "x".repeat(2000));
    rig.sidecar
        .store
        .fail("pullOps", "remote.auth-required", &echo);

    let error = rig.engine.sync_now(Some(&id)).await.unwrap_err();

    assert_eq!(error.code, "sync.remoteFailed");
    assert!(!error.message.contains(SECRET) && error.message.contains("***"));
    assert!(error.message.len() <= 1024);
    let seen = crate::test_support::until(&mut events, |e| {
        matches!(
            e,
            crate::EngineEvent::SyncStateChanged { error: Some(_), .. }
        )
    })
    .await;
    assert!(!format!("{seen:?}").contains(SECRET));
}

#[tokio::test]
async fn a_pass_pushes_the_library_through_the_sidecar() {
    let rig = Rig::build(
        |bed| {
            bed.game(1);
        },
        |_| {},
    )
    .await;
    let id = rig.add("a").await.remote_id;

    let report = rig.engine.sync_now(Some(&id)).await.unwrap();

    assert!(report.remotes[0].pushed > 0, "{report:?}");
    assert!(!rig.sidecar.store.state().ops.is_empty());
    assert_eq!(
        &rig.sidecar.store.methods()[..3],
        ["initialize", "configure", "status"]
    );
}
