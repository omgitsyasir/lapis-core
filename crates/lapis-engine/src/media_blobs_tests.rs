use std::fs;

use lapis_domain::MediaOverride;
use lapis_fs::{BlobStore, hash_bytes};
use uuid::Uuid;

use super::*;
use crate::test_support::Bed;
use crate::{MediaOverrideInput, UserDetailsInput};

/// A game whose cover is a local copy `media/<id>/user/<hash>.png` of `bytes`, with no size.
fn with_copy(bed: &Bed, bytes: &str, size: Option<u64>) -> (Uuid, String, String) {
    let id = bed.game(70);
    let hash = hash_bytes(bytes.as_bytes());
    let path = format!("{id}/user/{hash}.png");
    bed.put(&format!("data/media/{path}"), bytes);
    let local = MediaOverride::Local {
        path: path.clone(),
        size_bytes: size,
    };
    bed.store()
        .edit_game(id, |game| {
            game.user.cover = Some(local);
            Ok(())
        })
        .unwrap();
    (id, path, hash)
}

#[test]
fn adopting_hashes_the_files_in_and_fills_the_sizes() {
    let bed = Bed::new();
    let (_, _, hash) = with_copy(&bed, "picture", None);
    let store = bed.store();

    assert_eq!(adopt_media(&store, &bed.path("data")).unwrap(), 1);

    assert!(
        BlobStore::in_data_dir(&bed.path("data"))
            .verify(&hash)
            .unwrap()
    );
    assert_eq!(store.local_media().unwrap()[0].2, Some(7));
    assert!(store.blob_roots().unwrap().blobs.contains(&hash));
    let ops = store.ops_since(0, 2000).unwrap();
    let cover = ops.iter().rfind(|o| o.op.field == "/user/cover").unwrap();
    assert_eq!(cover.op.value.as_ref().unwrap()["blob"], hash);
    // Again: nothing new.
    let seq = store.newest_op_seq().unwrap();
    adopt_media(&store, &bed.path("data")).unwrap();
    assert_eq!(store.newest_op_seq().unwrap(), seq);
}

#[test]
fn a_missing_file_is_skipped_by_adoption() {
    let bed = Bed::new();
    let (_, path, _) = with_copy(&bed, "picture", None);
    fs::remove_file(bed.path(&format!("data/media/{path}"))).unwrap();
    assert_eq!(adopt_media(&bed.store(), &bed.path("data")).unwrap(), 0);
}

#[test]
fn a_received_override_is_written_from_the_blob_store_and_a_missing_blob_is_counted() {
    let bed = Bed::new();
    let (_, path, hash) = with_copy(&bed, "picture", Some(7));
    let blobs = BlobStore::in_data_dir(&bed.path("data"));
    blobs.put_bytes(b"picture").unwrap();
    fs::remove_file(bed.path(&format!("data/media/{path}"))).unwrap();
    let store = bed.store();

    assert_eq!(
        materialize_media(&store, &bed.path("data")).unwrap(),
        (1, 0)
    );
    assert_eq!(bed.read(&format!("data/media/{path}")), "picture");
    assert_eq!(
        materialize_media(&store, &bed.path("data")).unwrap(),
        (0, 0)
    );

    fs::remove_file(bed.path(&format!("data/media/{path}"))).unwrap();
    fs::remove_file(blobs.path(&hash).unwrap()).unwrap();
    assert_eq!(
        materialize_media(&store, &bed.path("data")).unwrap(),
        (0, 1)
    );
}

#[tokio::test]
async fn a_file_picked_through_the_engine_goes_into_the_blob_store_with_its_size() {
    let bed = Bed::new();
    let id = bed.game(70);
    bed.put("pick.png", "pixels");
    let (engine, _) = bed.open().await;
    let input = UserDetailsInput {
        cover: Some(MediaOverrideInput::File {
            source: bed.path("pick.png"),
        }),
        ..Default::default()
    };

    let game = engine.set_user_details(id, input).await.unwrap();

    let hash = hash_bytes(b"pixels");
    let Some(MediaOverride::Local { size_bytes, .. }) = game.user.cover else {
        panic!("expected a local cover");
    };
    assert_eq!(size_bytes, Some(6));
    assert!(
        BlobStore::in_data_dir(&bed.path("data"))
            .verify(&hash)
            .unwrap()
    );
    engine.shutdown().await;
}
