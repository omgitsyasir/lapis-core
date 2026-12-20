//! `identity`, `friends` and `joinMailbox` are not registered: no instance carries them,
//! whatever it was opted in to (`protocol/v1/lapis-sync.md` §6.8).

use lapis_domain::{Dataset, FriendField, Hlc, OpChange, OpKind, RemoteEncryption, SyncOp, UserId};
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

const LOCAL: [&str; 6] = [
    "userKey",
    "deviceCertificate",
    "friend",
    "invite",
    "joinRequest",
    "friendToken",
];

/// Something of each of the three datasets, and nothing else to tell them by.
async fn write_local_ops(rig: &Rig) {
    rig.engine.create_identity().await.unwrap();
    let store = &rig.engine.shared().store;
    let user = UserId::from_public_key(&[1; 32]);
    store
        .write_friend_fields(&user, &[(FriendField::State, Some(json!("friend")))])
        .unwrap();
    for (kind, entity) in [
        (OpKind::Invite, "i"),
        (OpKind::FriendToken, "t"),
        (OpKind::JoinRequest, REQUEST),
    ] {
        let change = OpChange::Set(json!({}));
        store.write_identity_op(kind, entity, change).unwrap();
    }
}

#[tokio::test]
async fn an_opted_in_instance_is_pushed_none_of_them() {
    let rig = Rig::new().await;
    let remote = rig.add("shared").await;
    assert_eq!(remote.encryption, RemoteEncryption::None);
    rig.engine
        .set_remote_private_datasets(&remote.remote_id, true)
        .await
        .unwrap();
    write_local_ops(&rig).await;
    rig.engine.sync_now(Some(&remote.remote_id)).await.unwrap();
    let kinds = pushed_kinds(&rig, &remote.remote_id);
    for local in LOCAL {
        assert!(!kinds.iter().any(|k| k == local), "{local} in {kinds:?}");
    }
}

/// What anyone with write access to the instance can put there: a friend record of their own
/// making, with their key and transport, and a `userKey` record, which nothing signs.
fn inject(rig: &Rig) -> UserId {
    let key = [7u8; 32];
    let user = UserId::from_public_key(&key);
    let public_key = lapis_domain::base64url_encode(&key);
    let friend = |field: FriendField, value: Value| (OpKind::Friend, field.entity(&user), value);
    let record = json!({"userId": user, "publicKey": public_key, "createdAtMs": 0});
    let ops = [
        friend(FriendField::PublicKey, json!(public_key)),
        friend(
            FriendField::PairTransport,
            json!({"kind": "server", "id": "theirs"}),
        ),
        friend(FriendField::State, json!("friend")),
        (OpKind::UserKey, user.to_string(), record),
        (
            OpKind::JoinRequest,
            REQUEST.to_owned(),
            json!({"requestId": REQUEST}),
        ),
    ];
    for (wall, (kind, entity, value)) in (1..).zip(ops) {
        let change = OpChange::Set(value);
        let op = SyncOp::local("intruder", Hlc::new(wall, 0), kind, &entity, "", change);
        let mut remote = rig.sidecar.store.state();
        remote.ops.push(serde_json::to_value(op).unwrap());
    }
    user
}

fn held(rig: &Rig) -> (usize, usize, usize) {
    let store = &rig.engine.shared().store;
    (
        store.friend_records().unwrap().len(),
        store.identity_ops(OpKind::UserKey).unwrap().len(),
        store.identity_ops(OpKind::JoinRequest).unwrap().len(),
    )
}

#[tokio::test]
async fn an_opted_in_instance_is_pulled_none_of_them() {
    let rig = Rig::new().await;
    let remote = rig.add("shared").await;
    rig.engine
        .set_remote_private_datasets(&remote.remote_id, true)
        .await
        .unwrap();
    inject(&rig);
    rig.engine.sync_now(Some(&remote.remote_id)).await.unwrap();
    assert_eq!(held(&rig), (0, 0, 0));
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
