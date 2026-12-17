//! An instance that comes to carry the private datasets starts over, once
//! (`protocol/v1/lapis-sync.md` §6.8).

use super::per_instance_tests::{per_instance, says, sync, write_identity_ops};
use crate::test_remote::Rig;

#[tokio::test]
async fn an_instance_starts_over_once_not_at_every_start() {
    let rig = Rig::with(per_instance).await;
    let remote = rig.add("shared").await;
    write_identity_ops(&rig).await;
    sync(&rig, &remote.remote_id).await;
    says(&rig, "endToEnd");
    sync(&rig, &remote.remote_id).await;

    let Rig {
        bed,
        engine,
        sidecar,
        secrets,
    } = rig;
    engine.shutdown().await;
    let pushes = sidecar.store.requests_of("pushOps").len();
    let pulls = sidecar.store.requests_of("pullOps").len();
    let engine = Rig::open(&bed, &sidecar, &secrets).await;
    engine.sync_now(Some(&remote.remote_id)).await.unwrap();
    assert_eq!(sidecar.store.requests_of("pushOps").len(), pushes);
    let later = sidecar.store.requests_of("pullOps").split_off(pulls);
    assert!(!later.is_empty());
    assert!(later.iter().all(|p| p["cursor"].is_string()), "{later:?}");
}
