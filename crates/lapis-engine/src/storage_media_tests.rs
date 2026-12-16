use std::path::Path;

use lapis_domain::{ArtworkImage, ArtworkKind};
use uuid::Uuid;

use crate::LapisEngine;
use crate::test_support::Bed;

/// A poster whose files are `{id}/{name}`, with a remote address or not.
fn poster(id: Uuid, name: &str, remote: bool) -> ArtworkImage {
    ArtworkImage {
        local_path: Some(format!("{id}/{name}")),
        remote_url: remote.then(|| "https://example.invalid/p.png".to_owned()),
        ..ArtworkImage::new(ArtworkKind::Poster)
    }
}

fn name(bed: &Bed, id: Uuid, file: &str, text: &str) {
    bed.put(&format!("data/media/{id}/{file}"), text);
}

fn exists(bed: &Bed, relative: &str) -> bool {
    Path::new(&bed.path(&format!("data/media/{relative}"))).exists()
}

fn name_images(bed: &Bed, id: Uuid, images: Vec<ArtworkImage>) {
    bed.store()
        .edit_game(id, |game| {
            game.artwork.images = images;
            Ok(())
        })
        .unwrap();
}

async fn open(bed: &Bed) -> LapisEngine {
    bed.open().await.0
}

#[tokio::test]
async fn clear_media_cache_removes_orphans_and_keeps_remote_backed_copies() {
    let bed = Bed::new();
    let id = bed.game(1);
    name_images(&bed, id, vec![poster(id, "cover.png", true)]);
    name(&bed, id, "cover.png", "cover!");
    name(&bed, id, "stale.png", "stale");
    let gone = Uuid::new_v4();
    bed.put(&format!("data/media/{gone}/old.png"), "12345678");
    bed.put(&format!("data/media/{gone}/sub/deeper.png"), "123");
    bed.put("data/media/loose.txt", "loose");
    let engine = open(&bed).await;

    let freed = engine.clear_media_cache().await.unwrap();

    // stale.png (5), the orphan folder (8 + 3) and the loose file (5).
    assert_eq!(freed, 5 + 8 + 3 + 5);
    // A copy with a remoteUrl stays: nothing re-fetches it, and the library shows it offline.
    assert!(exists(&bed, &format!("{id}/cover.png")));
    assert!(!exists(&bed, &format!("{id}/stale.png")));
    assert!(!exists(&bed, &gone.to_string()));
    assert!(!exists(&bed, "loose.txt"));
    assert_eq!(engine.clear_media_cache().await.unwrap(), 0);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_copy_with_no_remote_address_stays() {
    let bed = Bed::new();
    let id = bed.game(1);
    let mut shot = poster(id, "only.png", false);
    shot.thumb_path = Some(format!("{id}/thumb.png"));
    name_images(&bed, id, vec![shot]);
    name(&bed, id, "only.png", "the only copy");
    name(&bed, id, "thumb.png", "thumb");
    let engine = open(&bed).await;

    assert_eq!(engine.clear_media_cache().await.unwrap(), 0);

    assert!(exists(&bed, &format!("{id}/only.png")));
    assert!(exists(&bed, &format!("{id}/thumb.png")));
    engine.shutdown().await;
}

#[tokio::test]
async fn user_achievement_and_dlc_folders_stay() {
    let bed = Bed::new();
    let id = bed.game(1);
    name(&bed, id, "user/mine.png", "mine");
    name(&bed, id, "achievements/icon.png", "icon");
    name(&bed, id, "dlc/art.png", "art");
    name(&bed, id, "unnamed.png", "xx");
    let engine = open(&bed).await;

    assert_eq!(engine.clear_media_cache().await.unwrap(), 2);

    for kept in ["user/mine.png", "achievements/icon.png", "dlc/art.png"] {
        assert!(exists(&bed, &format!("{id}/{kept}")), "{kept}");
    }
    assert!(!exists(&bed, &format!("{id}/unnamed.png")));
    engine.shutdown().await;
}

#[tokio::test]
async fn clear_media_cache_writes_no_record() {
    let bed = Bed::new();
    let id = bed.game(1);
    name_images(&bed, id, vec![poster(id, "cover.png", true)]);
    name(&bed, id, "cover.png", "cover!");
    name(&bed, id, "stale.png", "stale");
    let engine = open(&bed).await;
    let store = &engine.shared().store;
    let game = store.game(id).unwrap().unwrap();
    let ops = store.ops_since(0, u32::MAX).unwrap().len();

    engine.clear_media_cache().await.unwrap();

    let after = store.game(id).unwrap().unwrap();
    assert_eq!(after, game);
    assert_eq!(after.artwork.images, game.artwork.images);
    assert_eq!(store.ops_since(0, u32::MAX).unwrap().len(), ops);
    engine.shutdown().await;
}

/// `mklink` takes `\` only; a path built with `/` reads as a switch.
#[cfg(windows)]
fn backslashed(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\")
}

/// Makes `at` lead to the folder `to`: a symlink, else on Windows a junction. `None` when
/// neither can be made here, else which one was.
fn link_dir(to: &Path, at: &Path) -> Option<&'static str> {
    #[cfg(unix)]
    if std::os::unix::fs::symlink(to, at).is_ok() {
        return Some("symlink");
    }
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_dir(to, at).is_ok() {
            return Some("symlink");
        }
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(backslashed(at))
            .arg(backslashed(to))
            .output();
        if made.is_ok_and(|o| o.status.success()) {
            return Some("junction");
        }
    }
    let _ = (to, at);
    None
}

#[tokio::test]
async fn a_link_in_the_media_folder_is_never_followed_for_a_live_game() {
    let bed = Bed::new();
    let id = bed.game(1);
    bed.put("elsewhere/unnamed.png", "not the engine's");
    std::fs::create_dir_all(bed.path("data/media")).unwrap();
    let Some(kind) = link_dir(
        &bed.path("elsewhere"),
        &bed.path(&format!("data/media/{id}")),
    ) else {
        eprintln!("skipped: no symlink or junction can be made here");
        return;
    };
    eprintln!("link kind that ran: {kind}");
    let engine = open(&bed).await;

    assert_eq!(engine.clear_media_cache().await.unwrap(), 0);

    assert_eq!(bed.read("elsewhere/unnamed.png"), "not the engine's");
    assert!(bed.path("elsewhere").is_dir());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_link_in_the_media_folder_is_never_followed_for_an_orphan() {
    let bed = Bed::new();
    bed.game(1);
    bed.put("elsewhere/keep.png", "not the engine's");
    std::fs::create_dir_all(bed.path("data/media")).unwrap();
    let gone = Uuid::new_v4();
    let Some(kind) = link_dir(
        &bed.path("elsewhere"),
        &bed.path(&format!("data/media/{gone}")),
    ) else {
        eprintln!("skipped: no symlink or junction can be made here");
        return;
    };
    eprintln!("link kind that ran: {kind}");
    let engine = open(&bed).await;

    assert_eq!(engine.clear_media_cache().await.unwrap(), 0);

    assert_eq!(bed.read("elsewhere/keep.png"), "not the engine's");
    engine.shutdown().await;
}

/// A real junction at `at` leading to `to`; the test fails when `mklink` does.
#[cfg(windows)]
fn junction(to: &Path, at: &Path) {
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(backslashed(at))
        .arg(backslashed(to))
        .output()
        .unwrap();
    assert!(
        made.status.success(),
        "mklink /J failed: {}{}",
        String::from_utf8_lossy(&made.stdout),
        String::from_utf8_lossy(&made.stderr)
    );
    // It is a junction, not a folder: Rust does not call it a plain directory.
    assert!(!std::fs::symlink_metadata(at).unwrap().is_dir());
}

#[cfg(windows)]
#[tokio::test]
async fn a_junction_in_the_media_folder_is_never_followed_for_a_live_game() {
    let bed = Bed::new();
    let id = bed.game(1);
    name_images(&bed, id, vec![poster(id, "named.png", false)]);
    bed.put("elsewhere/named.png", "named");
    bed.put("elsewhere/unnamed.png", "not the engine's");
    std::fs::create_dir_all(bed.path("data/media")).unwrap();
    junction(
        &bed.path("elsewhere"),
        &bed.path(&format!("data/media/{id}")),
    );
    let engine = open(&bed).await;

    assert_eq!(engine.clear_media_cache().await.unwrap(), 0);

    assert_eq!(bed.read("elsewhere/named.png"), "named");
    assert_eq!(bed.read("elsewhere/unnamed.png"), "not the engine's");
    assert!(bed.path("elsewhere").is_dir());
    engine.shutdown().await;
}

#[cfg(windows)]
#[tokio::test]
async fn a_junction_in_the_media_folder_is_never_followed_for_an_orphan() {
    let bed = Bed::new();
    bed.game(1);
    bed.put("elsewhere/named.png", "named");
    bed.put("elsewhere/unnamed.png", "not the engine's");
    std::fs::create_dir_all(bed.path("data/media")).unwrap();
    let gone = Uuid::new_v4();
    junction(
        &bed.path("elsewhere"),
        &bed.path(&format!("data/media/{gone}")),
    );
    let engine = open(&bed).await;

    assert_eq!(engine.clear_media_cache().await.unwrap(), 0);

    assert_eq!(bed.read("elsewhere/named.png"), "named");
    assert_eq!(bed.read("elsewhere/unnamed.png"), "not the engine's");
    assert!(bed.path("elsewhere").is_dir());
    engine.shutdown().await;
}
