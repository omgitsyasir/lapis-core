use std::fs;

use lapis_domain::{ArtworkKind, LogoPin, StreamKind};

use super::*;
use crate::test_support::Bed;

fn input(kind: ArtworkKind, source: Option<PathBuf>) -> ArtworkInput {
    ArtworkInput {
        kind,
        source,
        thumb_source: None,
        remote_url: None,
        thumb_url: None,
        stream_url: None,
        stream_kind: None,
        title: None,
        sort_order: 0,
    }
}

fn request(images: Vec<ArtworkInput>) -> ArtworkRequest {
    ArtworkRequest {
        images,
        logo_position: None,
    }
}

/// The names in the game's media folder, sorted.
fn files(engine: &LapisEngine, id: Uuid) -> Vec<String> {
    let Ok(entries) = fs::read_dir(engine.media_root().join(id.to_string())) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// False where this user may not make links.
fn link(to: &Path, at: &Path) -> bool {
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(to, at);
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(to, at);
    made.is_ok()
}

#[tokio::test]
async fn files_are_copied_in_replaced_and_kept_when_passed_again() {
    let bed = Bed::new();
    let id = bed.game(70);
    bed.put("art/poster.PNG", "poster");
    bed.put("art/thumb.jpg", "thumb");
    bed.put("art/clip.webm", "clip");
    bed.put("data/media/steam_70/cover.jpg", "launcher's");
    let (engine, _) = bed.open().await;

    let mut video = input(ArtworkKind::Video, Some(bed.path("art/clip.webm")));
    video.thumb_source = Some(bed.path("art/thumb.jpg"));
    video.stream_url = Some("https://example.invalid/v.m3u8".into());
    video.stream_kind = Some(StreamKind::Hls);
    let mut first = request(vec![
        input(ArtworkKind::Poster, Some(bed.path("art/poster.PNG"))),
        video,
    ]);
    first.logo_position = Some(LogoPosition {
        pin: LogoPin::Center,
        width_pct: 100.0,
        height_pct: 0.5,
    });
    let artwork = engine.set_artwork(id, first).await.unwrap().artwork;

    assert_eq!(artwork.logo_position.unwrap().pin, LogoPin::Center);
    let poster = artwork.images[0].local_path.clone().unwrap();
    assert!(poster.starts_with(&format!("{id}/")) && poster.ends_with(".png"));
    assert!(!poster.contains('\\'));
    let on_disk = engine.media_root().join(&poster);
    assert_eq!(fs::read_to_string(&on_disk).unwrap(), "poster");
    assert!(
        artwork.images[1]
            .thumb_path
            .as_ref()
            .unwrap()
            .ends_with(".jpg")
    );
    assert_eq!(files(&engine, id).len(), 3);

    let again = request(vec![input(ArtworkKind::Poster, Some(on_disk.clone()))]);
    let kept = engine.set_artwork(id, again).await.unwrap().artwork;
    assert_eq!(kept.images[0].local_path.as_deref(), Some(poster.as_str()));
    assert_eq!(kept.logo_position, None);
    assert_eq!(files(&engine, id).len(), 1);
    assert_eq!(fs::read_to_string(&on_disk).unwrap(), "poster");

    engine.set_artwork(id, request(Vec::new())).await.unwrap();
    assert!(files(&engine, id).is_empty());
    assert_eq!(bed.read("data/media/steam_70/cover.jpg"), "launcher's");
    assert_eq!(bed.read("art/poster.PNG"), "poster");
    engine.shutdown().await;
}

#[tokio::test]
async fn a_refused_request_changes_neither_record_nor_disk() {
    let bed = Bed::new();
    let id = bed.game(70);
    for name in ["ok.png", "logo.svg", "clip.mp4", "new.png"] {
        bed.put(&format!("art/{name}"), name);
    }
    let big = fs::File::create(bed.path("art/big.png")).unwrap();
    big.set_len(IMAGE_LIMIT + 1).unwrap();
    let (engine, _) = bed.open().await;
    let poster = |name: &str| input(ArtworkKind::Poster, Some(bed.path(name)));
    let first = request(vec![poster("art/ok.png")]);
    let before = engine.set_artwork(id, first).await.unwrap().artwork;
    let on_disk = files(&engine, id);

    let mut cases = vec![
        (poster("art/logo.svg"), "media.unsupportedType"),
        (poster("art/clip.mp4"), "media.unsupportedType"),
        (poster("art/big.png"), "media.tooLarge"),
        (poster("art/missing.png"), "media.invalidSource"),
        (poster("art"), "media.invalidSource"),
        (input(ArtworkKind::Hero, None), "media.invalidSource"),
    ];
    if link(&bed.path("art/ok.png"), &bed.path("art/link.png")) {
        cases.push((poster("art/link.png"), "media.invalidSource"));
    }
    for (bad, code) in cases {
        // A good file first: it must not be copied either.
        let images = vec![poster("art/new.png"), bad];
        let refused = engine.set_artwork(id, request(images)).await.unwrap_err();
        assert_eq!(refused.code, code, "{}", refused.message);
    }
    for percent in [0.0, 100.1, f32::NAN] {
        let mut logo = request(Vec::new());
        logo.logo_position = Some(LogoPosition {
            pin: LogoPin::TopLeft,
            width_pct: percent,
            height_pct: 10.0,
        });
        let refused = engine.set_artwork(id, logo).await.unwrap_err();
        assert_eq!(refused.code, "media.invalidSource");
    }
    let many = vec![input(ArtworkKind::Other, None); MAX_IMAGES + 1];
    let refused = engine.set_artwork(id, request(many)).await.unwrap_err();
    assert_eq!(refused.code, "media.tooLarge");

    assert_eq!(engine.game(id).await.unwrap().unwrap().artwork, before);
    assert_eq!(files(&engine, id), on_disk);

    let other = Uuid::new_v4();
    let request = request(vec![poster("art/ok.png")]);
    let refused = engine.set_artwork(other, request).await.unwrap_err();
    assert_eq!(refused.code, "game.notFound");
    assert!(files(&engine, other).is_empty());
    engine.shutdown().await;
}
