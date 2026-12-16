use crate::*;

fn img(kind: ArtworkKind, path: &str, order: i32) -> ArtworkImage {
    ArtworkImage {
        local_path: Some(path.into()),
        sort_order: order,
        ..ArtworkImage::new(kind)
    }
}

fn provider_game() -> GameEntity {
    let mut game = GameEntity::new(CanonicalId::steam(1), "G");
    game.artwork.logo = Some(img(ArtworkKind::Logo, "p/logo.png", 0));
    game.artwork.screenshots = vec![Screenshot {
        full: img(ArtworkKind::Screenshot, "p/s.png", 0),
        thumb: None,
    }];
    game.artwork.trailers = vec![Trailer {
        webm: Some("https://e.invalid/p.webm".into()),
        ..Trailer::default()
    }];
    game
}

#[test]
fn provider_values_show_without_an_override() {
    let eff = EffectiveDetails::of(&provider_game());
    assert_eq!(eff.logo.unwrap().local_path.as_deref(), Some("p/logo.png"));
    assert_eq!(eff.screenshots.len(), 1);
    assert_eq!(eff.trailers.len(), 1);
}

#[test]
fn user_overrides_win() {
    let mut game = provider_game();
    game.user.logo = Some(MediaOverride::Local {
        path: "u/l.png".into(),
        size_bytes: None,
    });
    game.user.screenshots = Some(vec![ScreenshotOverride {
        full: MediaOverride::Remote {
            url: "https://e.invalid/s.png".into(),
        },
        thumb: Some(MediaOverride::Local {
            path: "u/t.png".into(),
            size_bytes: None,
        }),
    }]);
    game.user.trailers = Some(vec![TrailerOverride {
        poster: Some(MediaOverride::Local {
            path: "u/p.png".into(),
            size_bytes: None,
        }),
        mp4: Some("https://e.invalid/u.mp4".into()),
        ..TrailerOverride::default()
    }]);

    let eff = EffectiveDetails::of(&game);
    let logo = eff.logo.unwrap();
    assert_eq!(
        (logo.kind, logo.local_path.as_deref()),
        (ArtworkKind::Logo, Some("u/l.png"))
    );
    let shot = &eff.screenshots[0];
    assert_eq!(
        shot.full.remote_url.as_deref(),
        Some("https://e.invalid/s.png")
    );
    assert_eq!(shot.full.kind, ArtworkKind::Screenshot);
    assert_eq!(
        shot.thumb.as_ref().unwrap().local_path.as_deref(),
        Some("u/t.png")
    );
    let trailer = &eff.trailers[0];
    assert_eq!(trailer.poster.as_ref().unwrap().kind, ArtworkKind::Video);
    assert_eq!(trailer.mp4.as_deref(), Some("https://e.invalid/u.mp4"));
    assert_eq!(trailer.webm, None);
}

#[test]
fn an_empty_override_hides_the_provider_lists() {
    let mut game = provider_game();
    game.user.screenshots = Some(vec![]);
    game.user.trailers = Some(vec![]);

    let eff = EffectiveDetails::of(&game);
    assert!(eff.screenshots.is_empty());
    assert!(eff.trailers.is_empty());
}

#[test]
fn legacy_images_fill_logo_and_screenshots() {
    let mut game = GameEntity::new(CanonicalId::steam(2), "L");
    game.artwork.images = vec![
        img(ArtworkKind::Logo, "old/logo.png", 0),
        img(ArtworkKind::Screenshot, "old/b.png", 2),
        img(ArtworkKind::Screenshot, "old/a.png", 1),
    ];

    let eff = EffectiveDetails::of(&game);
    assert_eq!(
        eff.logo.unwrap().local_path.as_deref(),
        Some("old/logo.png")
    );
    let paths: Vec<_> = eff
        .screenshots
        .iter()
        .map(|s| s.full.local_path.as_deref().unwrap())
        .collect();
    assert_eq!(paths, ["old/a.png", "old/b.png"]);
    assert!(eff.screenshots.iter().all(|s| s.thumb.is_none()));
}
