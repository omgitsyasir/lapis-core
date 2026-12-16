use chrono::{TimeZone, Utc};

use crate::*;

fn now() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap()
}

fn remote(url: &str) -> MediaOverride {
    MediaOverride::Remote { url: url.into() }
}

fn local(path: &str) -> MediaOverride {
    MediaOverride::Local {
        path: path.into(),
        size_bytes: None,
    }
}

fn shot(path: &str) -> ScreenshotOverride {
    ScreenshotOverride {
        full: local(path),
        thumb: None,
    }
}

fn trailer(webm: &str) -> TrailerOverride {
    TrailerOverride {
        webm: Some(webm.into()),
        ..TrailerOverride::default()
    }
}

fn field(details: UserDetails) -> String {
    details.check(now()).unwrap_err().field
}

#[test]
fn documents_without_the_media_fields_load() {
    let details: UserDetails = serde_json::from_str("{}").unwrap();
    assert_eq!(details.logo, None);
    assert_eq!(details.screenshots, None);
    assert_eq!(details.trailers, None);
}

#[test]
fn counts_are_capped() {
    let many = |n| UserDetails {
        screenshots: Some((0..n).map(|i| shot(&format!("id/{i}.png"))).collect()),
        ..UserDetails::default()
    };
    assert_eq!(field(many(65)), "screenshots");
    assert!(many(64).check(now()).is_ok());

    let trailers = |n| UserDetails {
        trailers: Some(
            (0..n)
                .map(|_| trailer("https://e.invalid/a.webm"))
                .collect(),
        ),
        ..UserDetails::default()
    };
    assert_eq!(field(trailers(17)), "trailers");
    assert!(trailers(16).check(now()).is_ok());
}

#[test]
fn trailers_need_an_http_stream() {
    let one = |t| UserDetails {
        trailers: Some(vec![t]),
        ..UserDetails::default()
    };
    assert_eq!(field(one(TrailerOverride::default())), "trailers[0]");
    assert_eq!(
        field(one(trailer("ftp://e.invalid/a.webm"))),
        "trailers[0].webm"
    );
    let file = TrailerOverride {
        mp4: Some("file:///a.mp4".into()),
        ..TrailerOverride::default()
    };
    assert_eq!(field(one(file)), "trailers[0].mp4");
}

#[test]
fn media_overrides_are_checked() {
    let logo = UserDetails {
        logo: Some(remote("ftp://e.invalid/l.png")),
        ..UserDetails::default()
    };
    assert_eq!(field(logo), "logo");

    let shots = UserDetails {
        screenshots: Some(vec![shot("id/../x.png")]),
        ..UserDetails::default()
    };
    assert_eq!(field(shots), "screenshots[0].full");
}

#[test]
fn normalized_blanks_names_and_streams() {
    let details = UserDetails {
        trailers: Some(vec![TrailerOverride {
            name: Some("  ".into()),
            mp4: Some(" https://e.invalid/a.mp4 ".into()),
            webm: Some("  ".into()),
            ..TrailerOverride::default()
        }]),
        ..UserDetails::default()
    }
    .normalized();

    let t = &details.trailers.unwrap()[0];
    assert_eq!(t.name, None);
    assert_eq!(t.webm, None);
    assert_eq!(t.mp4.as_deref(), Some("https://e.invalid/a.mp4"));
}

#[test]
fn local_media_paths_cover_the_new_slots() {
    let details = UserDetails {
        logo: Some(local("id/user/l.png")),
        screenshots: Some(vec![ScreenshotOverride {
            full: local("id/user/s.png"),
            thumb: Some(local("id/user/t.png")),
        }]),
        trailers: Some(vec![TrailerOverride {
            poster: Some(local("id/user/p.png")),
            ..trailer("https://e.invalid/a.webm")
        }]),
        ..UserDetails::default()
    };
    let paths: Vec<&str> = details.local_media_paths().collect();
    assert_eq!(
        paths,
        [
            "id/user/l.png",
            "id/user/s.png",
            "id/user/t.png",
            "id/user/p.png"
        ]
    );
}
