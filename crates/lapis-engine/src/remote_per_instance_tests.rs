//! What `remote.encryption: "perInstance"` lets through to an instance
//! (`protocol/v1/lapis-sync.md` §6.1, §6.8).

use lapis_domain::{FriendField, Hlc, OpChange, OpKind, RemoteEncryption, SyncOp, UserId};
use serde_json::{Value, json};

use crate::test_remote::Rig;

const REQUEST: &str = "00000000-0000-4000-8000-000000000001";

pub(super) fn per_instance(manifest: &mut Value) {
    manifest["remote"]["encryption"] = json!("perInstance");
}

pub(super) fn status(encryption: &str) -> Value {
    json!({"state": "ok", "encryption": encryption})
}

pub(super) fn says(rig: &Rig, encryption: &str) {
    rig.sidecar.store.state().default_status = status(encryption);
}

/// Every op sent in a `pushOps`, repeats included, in order.
pub(super) fn pushed(rig: &Rig) -> Vec<Value> {
    let requests = rig.sidecar.store.requests_of("pushOps");
    let ops = requests.iter().flat_map(|p| p["ops"].as_array().cloned());
    ops.flatten().collect()
}

pub(super) fn pushed_of(rig: &Rig, kind: &str) -> usize {
    pushed(rig).iter().filter(|op| op["kind"] == kind).count()
}

pub(super) fn friends(rig: &Rig) -> usize {
    rig.engine.shared().store.friend_records().unwrap().len()
}

/// An identity and a join mailbox op, so there is something of each to push.
pub(super) async fn write_identity_ops(rig: &Rig) {
    rig.engine.create_identity().await.unwrap();
    let store = &rig.engine.shared().store;
    let request = json!({"requestId": REQUEST});
    store
        .write_identity_op(OpKind::JoinRequest, REQUEST, OpChange::Set(request))
        .unwrap();
}

/// A friend record that only the remote holds.
pub(super) fn remote_friend(rig: &Rig, seed: u8) {
    let user = UserId::from_public_key(&[seed; 32]);
    let change = OpChange::Set(json!("friend"));
    let entity = FriendField::State.entity(&user);
    let hlc = Hlc::new(u64::from(seed), 0);
    let op = SyncOp::local("elsewhere", hlc, OpKind::Friend, &entity, "", change);
    let value = serde_json::to_value(op).unwrap();
    rig.sidecar.store.state().ops.push(value);
}

pub(super) async fn sync(rig: &Rig, id: &str) {
    rig.engine.sync_now(Some(id)).await.unwrap();
}

#[tokio::test]
async fn the_opt_in_does_not_open_a_per_instance_remote() {
    let rig = Rig::with(per_instance).await;
    let remote = rig.add("shared").await;
    write_identity_ops(&rig).await;
    let dto = rig
        .engine
        .set_remote_private_datasets(&remote.remote_id, true)
        .await
        .unwrap();
    assert!(dto.sync_private_datasets);
    remote_friend(&rig, 2);
    sync(&rig, &remote.remote_id).await;
    assert_eq!((friends(&rig), pushed_of(&rig, "userKey")), (0, 0));
}

#[tokio::test]
async fn a_config_change_forgets_what_the_instance_said_of_encryption() {
    let rig = Rig::with(per_instance).await;
    says(&rig, "endToEnd");
    let remote = rig.add("shared").await;
    let encryption = Some(RemoteEncryption::EndToEnd);
    assert_eq!(remote.status.encryption, encryption);
    rig.sidecar.store.state().invalid = Some(vec!["/bucket".into()]);
    let config = json!({"bucket": "other"});
    rig.engine
        .update_remote(&remote.remote_id, config)
        .await
        .unwrap_err();
    let kept = rig.engine.remotes().await.unwrap().remove(0);
    assert_eq!(kept.status.encryption, None);
}
