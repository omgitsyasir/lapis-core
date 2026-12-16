use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use serde_json::json;

use crate::*;

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap()
}

fn full() -> UserDetails {
    UserDetails {
        sort_title: Some("Sort".into()),
        released_on: NaiveDate::from_ymd_opt(2004, 11, 16),
        developers: Some(vec!["Dev".into()]),
        publishers: Some(vec![]),
        genres: Some(vec!["RPG".into()]),
        tags: None,
        completion_status: CompletionStatus::OnHold,
        description: Some("Line one\nline two".into()),
        links: vec![GameLink {
            label: "Wiki".into(),
            url: "https://example.invalid/w".into(),
        }],
        hidden: true,
        favorite: true,
        playtime_seconds_override: Some(10),
        play_count_override: Some(2),
        last_played_override: Some(now() - Duration::days(1)),
        icon: Some(MediaOverride::Remote {
            url: "https://example.invalid/i.png".into(),
        }),
        cover: Some(MediaOverride::Local {
            path: "id/user/abc.png".into(),
            size_bytes: None,
        }),
        background: None,
        ..UserDetails::default()
    }
}

fn err(details: UserDetails) -> String {
    details.check(now()).unwrap_err().field
}

fn game() -> GameEntity {
    GameEntity::new(CanonicalId::parse("local:x").unwrap(), "Title")
}

#[test]
fn serde_shape_is_camel_case() {
    let value = serde_json::to_value(full()).unwrap();
    assert_eq!(value["completionStatus"], "onHold");
    assert_eq!(value["releasedOn"], "2004-11-16");
    assert_eq!(value["tags"], json!(null));
    assert_eq!(value["publishers"], json!([]));
    assert_eq!(
        value["icon"],
        json!({"kind": "remote", "url": "https://example.invalid/i.png"})
    );
    assert_eq!(
        value["cover"],
        json!({"kind": "local", "path": "id/user/abc.png"})
    );
    let back: UserDetails = serde_json::from_value(value).unwrap();
    assert_eq!(back, full());
    assert_eq!(
        UserDetails::default().completion_status,
        CompletionStatus::NotPlayed
    );
}

#[test]
fn old_documents_load_with_defaults() {
    let mut value = serde_json::to_value(game()).unwrap();
    let object = value.as_object_mut().unwrap();
    object.remove("user");
    object.remove("effective");
    let loaded: GameEntity = serde_json::from_value(value).unwrap();
    assert_eq!(loaded.user, UserDetails::default());
    assert_eq!(loaded.effective, EffectiveDetails::default());
}

#[test]
fn local_paths_listed() {
    assert_eq!(
        full().local_media_paths().collect::<Vec<_>>(),
        ["id/user/abc.png"]
    );
}

#[test]
fn normalized_trims_and_dedupes() {
    let details = UserDetails {
        sort_title: Some("  ".into()),
        description: Some(" hi ".into()),
        tags: Some(vec![" A ".into(), "a".into(), "".into(), "B".into()]),
        links: vec![GameLink {
            label: " L ".into(),
            url: " https://x.invalid ".into(),
        }],
        ..Default::default()
    }
    .normalized();
    assert_eq!(details.sort_title, None);
    assert_eq!(details.description.as_deref(), Some("hi"));
    assert_eq!(details.tags, Some(vec!["A".to_owned(), "B".to_owned()]));
    assert_eq!(details.links[0].label, "L");
    assert_eq!(details.links[0].url, "https://x.invalid");
}

#[test]
fn check_accepts_full_value() {
    assert_eq!(full().check(now()), Ok(()));
}

#[test]
fn check_refuses_each_rule() {
    let link = |url: &str| GameLink {
        label: "l".into(),
        url: url.into(),
    };
    let with_links = |links| UserDetails {
        links,
        ..Default::default()
    };
    assert_eq!(
        err(with_links(vec![link("https://a.invalid"); 65])),
        "links"
    );
    let long = GameLink {
        label: "x".repeat(121),
        url: "https://a.invalid".into(),
    };
    assert_eq!(err(with_links(vec![long])), "links[0].label");
    for bad in [
        "javascript:alert(1)",
        "ftp://x.invalid",
        "https://a b",
        "https://a\u{7}",
        "http://",
    ] {
        assert_eq!(err(with_links(vec![link(bad)])), "links[0].url", "{bad}");
    }
    assert_eq!(
        err(UserDetails {
            genres: Some(vec!["g".into(); 129]),
            ..Default::default()
        }),
        "genres"
    );
    let tags = Some(vec!["a".into(), "t".repeat(201)]);
    assert_eq!(
        err(UserDetails {
            tags,
            ..Default::default()
        }),
        "tags[1]"
    );
    let old = NaiveDate::from_ymd_opt(1899, 1, 1);
    assert_eq!(
        err(UserDetails {
            released_on: old,
            ..Default::default()
        }),
        "releasedOn"
    );
    let future = Some(now() + Duration::days(2));
    assert_eq!(
        err(UserDetails {
            last_played_override: future,
            ..Default::default()
        }),
        "lastPlayedOverride"
    );
    let over = Some(MAX_PLAYTIME_SECONDS + 1);
    assert_eq!(
        err(UserDetails {
            playtime_seconds_override: over,
            ..Default::default()
        }),
        "playtimeSecondsOverride"
    );
    let count = Some(MAX_PLAY_COUNT + 1);
    assert_eq!(
        err(UserDetails {
            play_count_override: count,
            ..Default::default()
        }),
        "playCountOverride"
    );
    let long = Some("d".repeat(MAX_DESCRIPTION_CHARS + 1));
    assert_eq!(
        err(UserDetails {
            description: long,
            ..Default::default()
        }),
        "description"
    );
    let file = Some(MediaOverride::Remote {
        url: "file:///x.png".into(),
    });
    assert_eq!(
        err(UserDetails {
            cover: file,
            ..Default::default()
        }),
        "cover"
    );
    for path in ["../x.png", "/abs.png", "a\\b.png", ""] {
        let local = Some(MediaOverride::Local {
            path: path.into(),
            size_bytes: None,
        });
        assert_eq!(
            err(UserDetails {
                background: local,
                ..Default::default()
            }),
            "background",
            "{path}"
        );
    }
}

#[test]
fn check_title_rules() {
    assert_eq!(check_title("  Hi  ").unwrap(), "Hi");
    assert!(check_title("   ").is_err());
    assert!(check_title("a\u{7}b").is_err());
    assert!(check_title(&"x".repeat(513)).is_err());
    assert!(check_title(&"x".repeat(512)).is_ok());
}

#[test]
fn effective_prefers_override_then_provider() {
    let mut game = game();
    game.metadata.sort_title = Some("Meta Sort".into());
    game.metadata.genres = vec!["Provider".into()];
    game.metadata.tags = vec!["T".into()];
    game.metadata.developers = vec!["D".into()];
    game.metadata.description = Some("provider".into());
    game.metadata.released_on = Some(Utc.with_ymd_and_hms(2001, 2, 3, 5, 0, 0).unwrap());
    game.playtime.record_session("pc", now(), 60);
    let mut poster = ArtworkImage::new(ArtworkKind::Poster);
    poster.remote_url = Some("https://example.invalid/p.jpg".into());
    game.artwork.images.push(poster.clone());

    let eff = EffectiveDetails::of(&game);
    assert_eq!(eff.sort_title, "Meta Sort");
    assert_eq!(eff.genres, ["Provider"]);
    assert_eq!(eff.description.as_deref(), Some("provider"));
    assert_eq!(eff.released_on, NaiveDate::from_ymd_opt(2001, 2, 3));
    assert_eq!(
        (eff.playtime_seconds, eff.play_count, eff.last_played),
        (60, 1, Some(now()))
    );
    assert_eq!(eff.cover, Some(poster));

    game.user = UserDetails {
        genres: Some(vec![]),
        developers: Some(vec!["Mine".into()]),
        sort_title: Some("Mine Sort".into()),
        playtime_seconds_override: Some(5),
        cover: Some(MediaOverride::Local {
            path: "a/user/b.png".into(),
            size_bytes: None,
        }),
        ..Default::default()
    };
    let eff = EffectiveDetails::of(&game);
    assert!(eff.genres.is_empty());
    assert_eq!(eff.developers, ["Mine"]);
    assert_eq!(eff.tags, ["T"]);
    assert_eq!(eff.sort_title, "Mine Sort");
    assert_eq!(eff.playtime_seconds, 5);
    assert_eq!(
        eff.cover.unwrap().local_path.as_deref(),
        Some("a/user/b.png")
    );

    game.metadata.sort_title = Some(" ".into());
    game.user.sort_title = None;
    assert_eq!(EffectiveDetails::of(&game).sort_title, "Title");
}
