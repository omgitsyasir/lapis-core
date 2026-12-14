use serde_json::json;

use crate::*;

fn img(kind: ArtworkKind, local: Option<&str>, thumb: Option<&str>) -> ArtworkImage {
    ArtworkImage {
        local_path: local.map(str::to_owned),
        thumb_path: thumb.map(str::to_owned),
        ..ArtworkImage::new(kind)
    }
}

fn rich() -> ArtworkSet {
    ArtworkSet {
        logo: Some(img(ArtworkKind::Logo, Some("id/logo.png"), None)),
        screenshots: vec![Screenshot {
            full: img(ArtworkKind::Screenshot, Some("id/s.png"), None),
            thumb: Some(img(ArtworkKind::Screenshot, Some("id/t.png"), None)),
        }],
        trailers: vec![Trailer {
            name: Some("Launch".into()),
            poster: Some(img(ArtworkKind::Video, Some("id/p.png"), None)),
            webm: Some("https://example.invalid/a.webm".into()),
            mp4: None,
            hls: None,
        }],
        ..ArtworkSet::default()
    }
}

#[test]
fn old_documents_load_without_the_media_fields() {
    let old = r#"{"images":[{"kind":"Poster","localPath":"p.jpg","remoteUrl":null}]}"#;
    let set: ArtworkSet = serde_json::from_str(old).unwrap();

    assert_eq!(set.logo, None);
    assert!(set.screenshots.is_empty());
    assert!(set.trailers.is_empty());
}

#[test]
fn a_full_set_round_trips_with_camel_case_keys() {
    let set = rich();
    let value = serde_json::to_value(&set).unwrap();

    assert!(value["logo"].is_object());
    assert!(value["screenshots"][0]["full"].is_object());
    assert!(value["screenshots"][0]["thumb"].is_object());
    let trailer = &value["trailers"][0];
    assert_eq!(trailer["name"], json!("Launch"));
    assert!(trailer["poster"].is_object());
    assert_eq!(trailer["webm"], json!("https://example.invalid/a.webm"));
    assert!(trailer.get("mp4").is_some() && trailer.get("hls").is_some());
    assert_eq!(serde_json::from_value::<ArtworkSet>(value).unwrap(), set);
}

#[test]
fn media_paths_lists_every_local_file() {
    let mut set = rich();
    set.images.push(img(
        ArtworkKind::Poster,
        Some("id/c.png"),
        Some("id/ct.png"),
    ));
    set.images.push(img(ArtworkKind::Hero, Some(""), None));

    let paths: Vec<&str> = set.media_paths().collect();
    for want in [
        "id/c.png",
        "id/ct.png",
        "id/logo.png",
        "id/s.png",
        "id/t.png",
        "id/p.png",
    ] {
        assert!(paths.contains(&want), "{want} missing from {paths:?}");
    }
    assert_eq!(paths.len(), 6);
}

#[test]
fn has_stream_needs_a_non_empty_stream() {
    let none = Trailer::default();
    let empty = Trailer {
        webm: Some(String::new()),
        mp4: Some(String::new()),
        hls: Some(String::new()),
        ..Trailer::default()
    };
    let one = Trailer {
        hls: Some("https://example.invalid/a.m3u8".into()),
        ..Trailer::default()
    };

    assert!(!none.has_stream());
    assert!(!empty.has_stream());
    assert!(one.has_stream());
}

#[test]
fn streams_come_in_webm_mp4_hls_order() {
    let trailer = Trailer {
        hls: Some("h".into()),
        webm: Some("w".into()),
        mp4: Some("m".into()),
        ..Trailer::default()
    };
    assert_eq!(trailer.streams().collect::<Vec<_>>(), ["w", "m", "h"]);
}
