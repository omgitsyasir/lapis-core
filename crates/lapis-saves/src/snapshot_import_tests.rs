use crate::SavesError;
use crate::test_nodes::{Device, at, game};

fn remote_manifest(b: &Device) -> String {
    b.put("remote");
    b.session().pre_launch(at(1)).unwrap();
    b.store.save_nodes(b.game).unwrap().remove(0).manifest
}

#[test]
fn missing_blobs_names_the_manifest_then_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let entity = game();
    let (a, b) = (
        Device::new(dir.path(), "a", &entity),
        Device::new(dir.path(), "b", &entity),
    );
    let manifest = remote_manifest(&b);
    let store = a.session().snapshots.clone();

    assert_eq!(
        store.missing_blobs(&manifest).unwrap(),
        vec![manifest.clone()]
    );

    // Only the manifest travelled.
    let bytes = b
        .session()
        .snapshots
        .blobs
        .read_verified(&manifest)
        .unwrap();
    store.blobs.put_bytes(&bytes).unwrap();
    let missing = store.missing_blobs(&manifest).unwrap();
    assert_eq!(missing.len(), 1);
    assert_ne!(missing[0], manifest);

    a.take_blobs(&b);
    assert!(store.missing_blobs(&manifest).unwrap().is_empty());
}

#[test]
fn importing_needs_every_file_and_writes_nothing_without_them() {
    let dir = tempfile::tempdir().unwrap();
    let entity = game();
    let (a, b) = (
        Device::new(dir.path(), "a", &entity),
        Device::new(dir.path(), "b", &entity),
    );
    let manifest = remote_manifest(&b);
    let store = a.session().snapshots.clone();
    let bytes = b
        .session()
        .snapshots
        .blobs
        .read_verified(&manifest)
        .unwrap();
    store.blobs.put_bytes(&bytes).unwrap();

    let result = store.import_manifest(&manifest);

    assert!(matches!(result, Err(SavesError::MissingBlob(_))));
    let remote_id = b.store.save_head(b.game).unwrap().unwrap().save_id;
    assert!(matches!(
        store.load(&remote_id),
        Err(SavesError::MissingSnapshot(_))
    ));
    let nothing = store.import_manifest(&"f".repeat(64));
    assert!(matches!(nothing, Err(SavesError::MissingBlob(_))));
}

#[test]
fn importing_gives_the_remote_snapshot_its_id_and_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let entity = game();
    let (a, b) = (
        Device::new(dir.path(), "a", &entity),
        Device::new(dir.path(), "b", &entity),
    );
    let manifest = remote_manifest(&b);
    let remote_id = b.store.save_head(b.game).unwrap().unwrap().save_id;
    a.take_blobs(&b);
    let store = a.session().snapshots.clone();

    let id = store.import_manifest(&manifest).unwrap();

    assert_eq!(id, remote_id);
    assert_eq!(store.import_manifest(&manifest).unwrap(), id);
    assert_eq!(store.load(&id).unwrap().files.len(), 1);
}
