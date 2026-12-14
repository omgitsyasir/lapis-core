use std::sync::Arc;

use lapis_domain::{ArtworkImage, ArtworkKind, ArtworkSet, GameEntity, Screenshot, Trailer};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::test_refresh::{Describers, Script, bare, game, open, staged};
use crate::test_support::Bed;
use crate::{ArtworkRequest, LapisEngine, RefreshOptions};

const REPLACE: RefreshOptions = RefreshOptions {
    replace: true,
    language: None,
};
const FILES: &[&str] = &["logo.png", "s1.png", "t1.png", "p.png"];

fn answer() -> Value {
    json!({
        "logo": {"file": "logo.png"},
        "screenshots": [
            {"full": {"file": "s1.png"}, "thumb": {"file": "t1.png"}},
            {"full": {"remoteUrl": "https://example.invalid/s2.jpg"}},
        ],
        "trailers": [
            {"name": "Launch", "poster": {"file": "p.png"}, "webm": "https://example.invalid/a.webm"},
            {"hls": "https://example.invalid/a.m3u8"},
        ],
    })
}

async fn setup() -> (Bed, Uuid, Arc<Describers>, LapisEngine) {
    let bed = Bed::new();
    let id = bed.seed(70, bare);
    let sidecars = Arc::new(Describers::default());
    let engine = open(&bed, &sidecars).await;
    (bed, id, sidecars, engine)
}

/// Asserts `<uuid>/<blake3>.<ext>` naming and that the file is there.
fn cached(engine: &LapisEngine, id: Uuid, path: &Option<String>) {
    let path = path.as_ref().unwrap();
    let name = path.strip_prefix(&format!("{id}/")).unwrap();
    let (stem, ext) = name.split_once('.').unwrap();
    assert_eq!((stem.len(), ext), (64, "png"), "{path}");
    assert!(stem.chars().all(|c| c.is_ascii_hexdigit()), "{path}");
    assert!(engine.media_root().join(path).is_file(), "{path}");
}

fn paths(engine: &LapisEngine, id: Uuid) -> Vec<String> {
    let folder = engine.media_root().join(id.to_string());
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|e| e.unwrap())
        .filter(|e| e.file_type().unwrap().is_file())
        .map(|e| e.file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

async fn refresh(engine: &LapisEngine, id: Uuid, replace: bool) -> GameEntity {
    let options = if replace {
        REPLACE
    } else {
        RefreshOptions::default()
    };
    engine.refresh_metadata(id, options).await.unwrap().game
}

#[tokio::test]
async fn staged_media_is_copied_and_remote_media_only_referenced() {
    let (_bed, id, sidecars, engine) = setup().await;
    sidecars.answer(answer(), FILES);

    let found = refresh(&engine, id, false).await;

    let art = &found.artwork;
    cached(&engine, id, &art.logo.as_ref().unwrap().local_path);
    let first = &art.screenshots[0];
    cached(&engine, id, &first.full.local_path);
    cached(&engine, id, &first.thumb.as_ref().unwrap().local_path);
    let second = &art.screenshots[1];
    assert!(second.full.local_path.is_none());
    assert_eq!(
        second.full.remote_url.as_deref(),
        Some("https://example.invalid/s2.jpg")
    );
    let trailer = &art.trailers[0];
    cached(&engine, id, &trailer.poster.as_ref().unwrap().local_path);
    assert_eq!(
        trailer.webm.as_deref(),
        Some("https://example.invalid/a.webm")
    );
    assert_eq!(
        art.trailers[1].hls.as_deref(),
        Some("https://example.invalid/a.m3u8")
    );
    assert_eq!(paths(&engine, id).len(), 4);
    engine.shutdown().await;
}

#[tokio::test]
async fn bad_media_fails_the_refresh_and_writes_nothing() {
    let (bed, id, sidecars, engine) = setup().await;
    let before = game(&engine, id).await;
    let cases = [
        ("no stream", json!({"trailers": [{"name": "x"}]}), vec![]),
        ("empty stream", json!({"trailers": [{"mp4": ""}]}), vec![]),
        (
            "ftp",
            json!({"trailers": [{"webm": "ftp://example.invalid/a"}]}),
            vec![],
        ),
        ("empty media", json!({"logo": {}}), vec![]),
        ("outside", json!({"logo": {"file": "../x.png"}}), vec![]),
        (
            "video",
            json!({"screenshots": [{"full": {"file": "c.mp4"}}]}),
            vec!["c.mp4"],
        ),
        (
            "text",
            json!({"trailers": [{"poster": {"file": "c.txt"}, "mp4": "https://e.invalid/a"}]}),
            vec!["c.txt"],
        ),
    ];
    for (what, result, files) in cases {
        sidecars.answer(result, &files);
        let refused = engine.refresh_metadata(id, REPLACE).await.unwrap_err();
        assert_eq!(refused.code, "metadata.invalid", "{what}");
    }
    assert_eq!(game(&engine, id).await, before);
    assert!(paths(&engine, id).is_empty());
    assert!(!staged(&bed, id));
    engine.shutdown().await;
}

#[tokio::test]
async fn lists_over_their_caps_keep_the_first_items() {
    let (_bed, id, sidecars, engine) = setup().await;
    let shots: Vec<Value> = (0..70)
        .map(|i| json!({"full": {"remoteUrl": format!("https://example.invalid/{i}.jpg")}}))
        .collect();
    let trailers: Vec<Value> = (0..20)
        .map(|i| json!({"webm": format!("https://example.invalid/{i}.webm")}))
        .collect();
    sidecars.answer(json!({"screenshots": shots, "trailers": trailers}), &[]);

    let result = engine.refresh_metadata(id, REPLACE).await.unwrap();

    assert_eq!(result.skipped, ["screenshots", "trailers"]);
    let art = result.game.artwork;
    assert_eq!((art.screenshots.len(), art.trailers.len()), (64, 16));
    let last = art.screenshots[63].full.remote_url.as_deref();
    assert_eq!(last, Some("https://example.invalid/63.jpg"));
    assert_eq!(
        art.trailers[15].webm.as_deref(),
        Some("https://example.invalid/15.webm")
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn later_refreshes_and_set_artwork_keep_the_media_files() {
    let (_bed, id, sidecars, engine) = setup().await;
    sidecars.answer(answer(), FILES);
    let first = refresh(&engine, id, false).await;
    let files = paths(&engine, id);

    // A refresh that sends nothing new neither blanks nor prunes.
    sidecars.set(Script {
        result: json!({}),
        ..Script::default()
    });
    let again = refresh(&engine, id, true).await;
    assert_eq!(again.artwork, first.artwork);
    assert_eq!(paths(&engine, id), files);

    // Replacing the images leaves the logo, screenshots and trailers alone.
    let request = ArtworkRequest::default();
    let set = engine.set_artwork(id, request).await.unwrap();
    assert!(set.artwork.images.is_empty());
    assert_eq!(set.artwork.logo, first.artwork.logo);
    assert_eq!(set.artwork.screenshots, first.artwork.screenshots);
    assert_eq!(set.artwork.trailers, first.artwork.trailers);
    assert_eq!(paths(&engine, id), files);
    engine.shutdown().await;
}

#[test]
fn rich_media_fills_gaps_and_is_replaced_only_by_what_was_sent() {
    let logo = |title: &str| ArtworkImage {
        title: Some(title.into()),
        ..ArtworkImage::new(ArtworkKind::Logo)
    };
    let shot = |title: &str| Screenshot {
        full: logo(title),
        thumb: None,
    };
    let trailer = |name: &str| Trailer {
        name: Some(name.into()),
        webm: Some("https://example.invalid/a.webm".into()),
        ..Trailer::default()
    };
    let old = ArtworkSet {
        logo: Some(logo("old")),
        screenshots: vec![shot("old")],
        ..Default::default()
    };
    let new = || (Some(logo("new")), vec![shot("new")], vec![trailer("new")]);
    let title = |set: &ArtworkSet| set.logo.as_ref().and_then(|l| l.title.clone());

    let mut kept = old.clone();
    crate::refresh_merge::rich_media(&mut kept, new(), false);
    assert_eq!(title(&kept).as_deref(), Some("old"));
    assert_eq!(kept.screenshots, old.screenshots);
    assert_eq!(kept.trailers, [trailer("new")]);

    let mut replaced = old.clone();
    crate::refresh_merge::rich_media(&mut replaced, new(), true);
    assert_eq!(title(&replaced).as_deref(), Some("new"));
    assert_eq!(replaced.screenshots, [shot("new")]);

    let mut silent = replaced.clone();
    crate::refresh_merge::rich_media(&mut silent, (None, vec![], vec![]), true);
    assert_eq!(silent, replaced);
}
