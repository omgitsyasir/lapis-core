use std::fs;
use std::path::PathBuf;

use lapis_domain::{ArtworkKind, CanonicalId};

use super::*;
use crate::test_support::Bed;
use crate::{ArtworkInput, ArtworkRequest};

fn art(kind: ArtworkKind, source: PathBuf) -> ArtworkInput {
    ArtworkInput {
        kind,
        source: Some(source),
        thumb_source: None,
        remote_url: None,
        thumb_url: None,
        stream_url: None,
        stream_kind: None,
        title: None,
        sort_order: 0,
    }
}

fn entry(app_id: u64, header: Option<PathBuf>) -> DlcInput {
    DlcInput {
        canonical_id: Some(CanonicalId::steam(app_id)),
        name: format!("DLC {app_id}"),
        header: header.map(|p| art(ArtworkKind::Other, p)),
        ..Default::default()
    }
}

fn header_path(game: &GameEntity, at: usize) -> String {
    let header = game.dlc[at].header.as_ref().unwrap();
    assert_eq!(header.kind, ArtworkKind::Header);
    header.local_path.clone().unwrap()
}

#[tokio::test]
async fn headers_are_copied_kept_and_removed_beside_the_artwork() {
    let bed = Bed::new();
    let id = bed.game(70);
    for name in ["poster.png", "one.PNG", "two.jpg"] {
        bed.put(&format!("art/{name}"), name);
    }
    let (engine, _) = bed.open().await;
    let poster = || ArtworkRequest {
        images: vec![art(ArtworkKind::Poster, bed.path("art/poster.png"))],
        logo_position: None,
    };
    let game = engine.set_artwork(id, poster()).await.unwrap();
    let poster_path = game.artwork.images[0].local_path.clone().unwrap();

    let list = vec![
        entry(71, Some(bed.path("art/one.PNG"))),
        entry(72, Some(bed.path("art/two.jpg"))),
    ];
    let game = engine.set_dlc(id, list).await.unwrap();
    let (one, two) = (header_path(&game, 0), header_path(&game, 1));
    assert!(one.starts_with(&format!("{id}/dlc/")) && one.ends_with(".png"));
    assert!(!one.contains('\\'));
    let root = engine.media_root();
    assert_eq!(fs::read_to_string(root.join(&one)).unwrap(), "one.PNG");

    engine.set_artwork(id, poster()).await.unwrap();
    assert!(root.join(&one).is_file() && root.join(&two).is_file());

    // A header passed back from the media folder stays where it is.
    let game = engine.set_dlc(id, vec![entry(71, Some(root.join(&one)))]);
    assert_eq!(header_path(&game.await.unwrap(), 0), one);
    assert!(root.join(&one).is_file());
    assert!(!root.join(&two).exists());
    assert!(root.join(&poster_path).is_file());

    let game = engine.set_dlc(id, Vec::new()).await.unwrap();
    assert!(game.dlc.is_empty());
    assert!(!root.join(&one).exists());
    assert!(root.join(&poster_path).is_file());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_refused_list_changes_neither_record_nor_disk() {
    let bed = Bed::new();
    let id = bed.game(70);
    for name in ["ok.png", "new.png", "clip.mp4"] {
        bed.put(&format!("art/{name}"), name);
    }
    let (engine, _) = bed.open().await;
    let first = vec![entry(71, Some(bed.path("art/ok.png")))];
    let before = engine.set_dlc(id, first).await.unwrap().dlc;
    let folder = engine.media_root().join(id.to_string()).join("dlc");
    let count = || fs::read_dir(&folder).unwrap().count();

    let unnamed = DlcInput {
        name: " ".into(),
        ..Default::default()
    };
    let cases = [
        (unnamed, "library.invalidDlc"),
        (entry(72, None), "library.invalidDlc"),
        (
            entry(73, Some(bed.path("art/clip.mp4"))),
            "media.unsupportedType",
        ),
        (
            entry(73, Some(bed.path("art/missing.png"))),
            "media.invalidSource",
        ),
    ];
    for (bad, code) in cases {
        // Good entries first: their files must not be copied either.
        let good = entry(72, Some(bed.path("art/new.png")));
        let refused = engine.set_dlc(id, vec![good, bad]).await.unwrap_err();
        assert_eq!(refused.code, code, "{}", refused.message);
    }
    let many = vec![entry(1, None); MAX_DLC + 1];
    let refused = engine.set_dlc(id, many).await.unwrap_err();
    assert_eq!(refused.code, "library.invalidDlc");

    assert_eq!(engine.game(id).await.unwrap().unwrap().dlc, before);
    assert_eq!(count(), 1);

    let other = Uuid::new_v4();
    let refused = engine.set_dlc(other, Vec::new()).await.unwrap_err();
    assert_eq!(refused.code, "game.notFound");
    engine.shutdown().await;
}
