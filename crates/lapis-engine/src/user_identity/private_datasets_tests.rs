//! Which instances carry the private datasets (`protocol/v1/lapis-sync.md` §6.8).

use lapis_domain::{Dataset, OpChange, OpKind, RemoteEncryption};
use serde_json::{Value, json};

use crate::test_remote::Rig;

const REQUEST: &str = "00000000-0000-4000-8000-000000000001";

/// The kinds of the ops pushed to the instance, in order.
fn pushed_kinds(rig: &Rig, remote_id: &str) -> Vec<String> {
    let requests = rig.sidecar.store.requests_of("pushOps");
    let mine = requests.iter().filter(|p| p["remoteId"] == remote_id);
    let ops = mine.flat_map(|p| p["ops"].as_array().cloned().unwrap_or_default());
    ops.map(|op| op["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn end_to_end(manifest: &mut Value) {
    manifest["remote"]["encryption"] = json!("endToEnd");
}

/// An identity op and a join mailbox op, so there is something of each to push.
async fn write_identity_ops(rig: &Rig) {
    rig.engine.create_identity().await.unwrap();
    let store = &rig.engine.shared().store;
    let request = json!({"requestId": REQUEST});
    store
        .write_identity_op(OpKind::JoinRequest, REQUEST, OpChange::Set(request))
        .unwrap();
}

#[tokio::test]
async fn an_instance_without_encryption_pushes_join_mailbox_but_not_identity() {
    let rig = Rig::new().await;
    let remote = rig.add("shared").await;
    assert_eq!(remote.encryption, RemoteEncryption::None);
    assert!(!remote.sync_private_datasets);
    write_identity_ops(&rig).await;
    rig.engine.sync_now(Some(&remote.remote_id)).await.unwrap();
    let kinds = pushed_kinds(&rig, &remote.remote_id);
    assert!(kinds.iter().any(|k| k == "joinRequest"), "{kinds:?}");
    for private in ["userKey", "deviceCertificate", "deviceRevocation"] {
        assert!(
            !kinds.iter().any(|k| k == private),
            "{private} in {kinds:?}"
        );
    }
}

#[tokio::test]
async fn opting_in_carries_identity() {
    let rig = Rig::new().await;
    let remote = rig.add("shared").await;
    let dto = rig
        .engine
        .set_remote_private_datasets(&remote.remote_id, true)
        .await
        .unwrap();
    assert!(dto.sync_private_datasets);
    let json = serde_json::to_value(&dto).unwrap();
    assert_eq!(json["syncPrivateDatasets"], true);
    assert_eq!(json["encryption"], "none");
    // What the row lists is unchanged: the engine adds identity and joinMailbox itself.
    assert!(!dto.datasets.contains(&Dataset::Identity));
    write_identity_ops(&rig).await;
    rig.engine.sync_now(Some(&remote.remote_id)).await.unwrap();
    let kinds = pushed_kinds(&rig, &remote.remote_id);
    for private in ["userKey", "deviceCertificate", "joinRequest"] {
        assert!(
            kinds.iter().any(|k| k == private),
            "{private} missing in {kinds:?}"
        );
    }

    let off = rig
        .engine
        .set_remote_private_datasets(&remote.remote_id, false)
        .await
        .unwrap();
    assert!(!off.sync_private_datasets);
}

#[tokio::test]
async fn turning_private_datasets_on_later_pushes_the_identity_history() {
    let rig = Rig::new().await;
    let remote = rig.add("shared").await;
    write_identity_ops(&rig).await;
    rig.engine.sync_now(Some(&remote.remote_id)).await.unwrap();
    // The pass moved past the identity ops without sending them.
    let before = pushed_kinds(&rig, &remote.remote_id);
    assert!(!before.iter().any(|k| k == "userKey"), "{before:?}");

    rig.engine
        .set_remote_private_datasets(&remote.remote_id, true)
        .await
        .unwrap();
    rig.engine.sync_now(Some(&remote.remote_id)).await.unwrap();
    let after = pushed_kinds(&rig, &remote.remote_id);
    for private in ["userKey", "deviceCertificate"] {
        assert!(after.iter().any(|k| k == private), "{private} in {after:?}");
    }
    let held = rig.sidecar.store.state().ops.len();

    // Off and on again changes nothing that was sent: the remote keeps each op once.
    for on in [false, true] {
        rig.engine
            .set_remote_private_datasets(&remote.remote_id, on)
            .await
            .unwrap();
    }
    rig.engine.sync_now(Some(&remote.remote_id)).await.unwrap();
    assert_eq!(rig.sidecar.store.state().ops.len(), held);
}

#[tokio::test]
async fn an_end_to_end_remote_carries_identity_without_an_opt_in() {
    let rig = Rig::with(end_to_end).await;
    let remote = rig.add("shared").await;
    assert_eq!(remote.encryption, RemoteEncryption::EndToEnd);
    assert_eq!(
        serde_json::to_value(&remote).unwrap()["encryption"],
        "endToEnd"
    );
    assert!(!remote.sync_private_datasets);
    write_identity_ops(&rig).await;
    rig.engine.sync_now(Some(&remote.remote_id)).await.unwrap();
    let kinds = pushed_kinds(&rig, &remote.remote_id);
    assert!(kinds.iter().any(|k| k == "userKey"), "{kinds:?}");
    assert!(kinds.iter().any(|k| k == "joinRequest"), "{kinds:?}");
}

#[tokio::test]
async fn identity_and_the_join_mailbox_are_not_chosen() {
    let rig = Rig::new().await;
    let remote = rig.add("shared").await;
    for wanted in [Dataset::Identity, Dataset::JoinMailbox] {
        let error = rig
            .engine
            .set_remote_datasets(&remote.remote_id, vec![Dataset::Library, wanted])
            .await
            .unwrap_err();
        assert_eq!(error.code, "sync.invalidRemoteConfig");
        assert_eq!(error.data.unwrap()["paths"], json!(["/datasets"]));
    }
    let kept = rig.engine.remotes().await.unwrap().remove(0);
    assert_eq!(kept.datasets, remote.datasets);
}

#[tokio::test]
async fn an_unknown_instance_is_not_found() {
    let rig = Rig::new().await;
    let error = rig
        .engine
        .set_remote_private_datasets("no-such-instance", true)
        .await
        .unwrap_err();
    assert_eq!(error.code, "sync.remoteNotFound");
}
