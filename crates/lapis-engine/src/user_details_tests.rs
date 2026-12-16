use std::fs;
use std::path::PathBuf;

use lapis_domain::{CompletionStatus, GameLink, MediaOverride};
use uuid::Uuid;

use crate::test_support::{Bed, until};
use crate::{EngineEvent, LapisEngine, MediaOverrideInput, UserDetailsInput};

fn file(bed: &Bed, name: &str) -> Option<MediaOverrideInput> {
    Some(MediaOverrideInput::File {
        source: bed.path(name),
    })
}

fn user_folder(engine: &LapisEngine, id: Uuid) -> PathBuf {
    engine.media_root().join(id.to_string()).join("user")
}

/// The names in the game's user media folder, sorted.
fn files(engine: &LapisEngine, id: Uuid) -> Vec<String> {
    let Ok(entries) = fs::read_dir(user_folder(engine, id)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn link(url: &str) -> GameLink {
    GameLink {
        label: "Wiki".into(),
        url: url.into(),
    }
}

#[tokio::test]
async fn details_round_trip_with_one_event() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();
    let input = UserDetailsInput {
        sort_title: Some(" Zed ".into()),
        tags: Some(vec!["a".into(), "A".into()]),
        completion_status: CompletionStatus::Beaten,
        links: vec![link("https://example.invalid")],
        favorite: true,
        playtime_seconds_override: Some(99),
        ..Default::default()
    };

    let game = engine.set_user_details(id, input).await.unwrap();

    assert_eq!(game.user.sort_title.as_deref(), Some("Zed"));
    assert_eq!(game.user.tags, Some(vec!["a".to_owned()]));
    assert_eq!(game.effective.sort_title, "Zed");
    assert_eq!(game.effective.playtime_seconds, 99);
    assert_eq!(game.effective.completion_status, CompletionStatus::Beaten);
    let stored = engine.game(id).await.unwrap().unwrap();
    assert_eq!(
        (&stored.user, &stored.effective),
        (&game.user, &game.effective)
    );
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::GameChanged { .. })
    })
    .await;
    assert_eq!(seen, [EngineEvent::GameChanged { game_id: id }]);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_second_call_replaces_the_whole_object() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let first = UserDetailsInput {
        tags: Some(vec!["x".into()]),
        links: vec![link("https://example.invalid")],
        ..Default::default()
    };
    engine.set_user_details(id, first).await.unwrap();

    let only_favorite = UserDetailsInput {
        favorite: true,
        ..Default::default()
    };
    let game = engine.set_user_details(id, only_favorite).await.unwrap();

    assert!(game.user.favorite && game.user.tags.is_none() && game.user.links.is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn invalid_details_change_nothing() {
    let bed = Bed::new();
    let id = bed.game(70);
    bed.put("art/c.png", "cover");
    let (engine, _) = bed.open().await;
    let before = engine.game(id).await.unwrap().unwrap();
    let with_cover = |mut input: UserDetailsInput| {
        input.cover = file(&bed, "art/c.png");
        input
    };

    let too_many = vec![link("https://example.invalid"); 65];
    let inputs = [
        UserDetailsInput {
            links: too_many,
            ..Default::default()
        },
        UserDetailsInput {
            links: vec![link("ftp://example.invalid")],
            ..Default::default()
        },
        UserDetailsInput {
            sort_title: Some("a\u{7}".into()),
            ..Default::default()
        },
    ];
    for input in inputs {
        let refused = engine.set_user_details(id, with_cover(input)).await;
        assert_eq!(refused.unwrap_err().code, "game.invalidDetails");
    }
    let bad_url = UserDetailsInput {
        background: Some(MediaOverrideInput::Url {
            url: "file:///x.png".into(),
        }),
        ..Default::default()
    };
    let refused = engine.set_user_details(id, with_cover(bad_url)).await;
    assert_eq!(refused.unwrap_err().code, "game.invalidDetails");

    assert_eq!(engine.game(id).await.unwrap().unwrap(), before);
    assert!(files(&engine, id).is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_file_is_copied_and_effective_follows() {
    let bed = Bed::new();
    let id = bed.game(70);
    bed.put("art/c.png", "cover");
    let (engine, _) = bed.open().await;
    let input = UserDetailsInput {
        cover: file(&bed, "art/c.png"),
        background: Some(MediaOverrideInput::Url {
            url: "https://example.invalid/b.jpg".into(),
        }),
        ..Default::default()
    };

    let game = engine.set_user_details(id, input).await.unwrap();

    let names = files(&engine, id);
    assert_eq!(names.len(), 1);
    assert!(names[0].ends_with(".png"));
    let path = format!("{id}/user/{}", names[0]);
    assert_eq!(
        game.user.cover,
        Some(MediaOverride::Local {
            path: path.clone(),
            size_bytes: Some(5)
        })
    );
    assert_eq!(game.effective.cover.unwrap().local_path, Some(path.clone()));
    assert_eq!(
        fs::read_to_string(engine.media_root().join(&path)).unwrap(),
        "cover"
    );
    let remote = MediaOverride::Remote {
        url: "https://example.invalid/b.jpg".into(),
    };
    assert_eq!(game.user.background, Some(remote));
    assert_eq!(bed.read("art/c.png"), "cover");
    engine.shutdown().await;
}

#[tokio::test]
async fn bad_sources_copy_nothing() {
    let bed = Bed::new();
    let id = bed.game(70);
    bed.put("art/ok.png", "ok");
    bed.put("art/notes.txt", "text");
    let (engine, _) = bed.open().await;

    for (name, code) in [
        ("art/gone.png", "media.invalidSource"),
        ("art/notes.txt", "media.unsupportedType"),
    ] {
        let input = UserDetailsInput {
            icon: file(&bed, "art/ok.png"),
            cover: file(&bed, name),
            ..Default::default()
        };
        let refused = engine.set_user_details(id, input).await.unwrap_err();
        assert_eq!(refused.code, code);
    }
    assert!(files(&engine, id).is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn keep_and_switching_prune_the_copies() {
    let bed = Bed::new();
    let id = bed.game(70);
    bed.put("art/a.png", "a");
    bed.put("art/b.png", "b");
    let (engine, _) = bed.open().await;
    let both = UserDetailsInput {
        icon: file(&bed, "art/a.png"),
        cover: file(&bed, "art/a.png"),
        background: file(&bed, "art/b.png"),
        ..Default::default()
    };
    engine.set_user_details(id, both).await.unwrap();
    assert_eq!(files(&engine, id).len(), 2);

    let keep = |cover| UserDetailsInput {
        icon: Some(MediaOverrideInput::Keep),
        cover,
        background: Some(MediaOverrideInput::Keep),
        ..Default::default()
    };
    let before = engine.game(id).await.unwrap().unwrap().user;
    let kept = engine
        .set_user_details(id, keep(Some(MediaOverrideInput::Keep)))
        .await
        .unwrap();
    assert_eq!(kept.user, before);

    // The icon still names a.png, so it stays when the cover leaves it.
    let url = MediaOverrideInput::Url {
        url: "https://example.invalid/c.png".into(),
    };
    let game = engine.set_user_details(id, keep(Some(url))).await.unwrap();
    assert_eq!(files(&engine, id).len(), 2);
    assert!(matches!(
        game.user.cover,
        Some(MediaOverride::Remote { .. })
    ));

    let none = UserDetailsInput {
        icon: Some(MediaOverrideInput::Keep),
        ..Default::default()
    };
    let game = engine.set_user_details(id, none).await.unwrap();
    assert_eq!(files(&engine, id).len(), 1);
    assert!(game.user.background.is_none());

    engine
        .set_user_details(id, UserDetailsInput::default())
        .await
        .unwrap();
    assert!(files(&engine, id).is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn set_title_trims_and_orders() {
    let bed = Bed::new();
    let first = bed.game(70);
    let second = bed.game(71);
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();

    let game = engine
        .set_title(second, "  Aardvark  ".into())
        .await
        .unwrap();

    assert_eq!(game.title, "Aardvark");
    assert_eq!(game.effective.title, "Aardvark");
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::GameChanged { .. })
    })
    .await;
    assert_eq!(seen, [EngineEvent::GameChanged { game_id: second }]);
    let order: Vec<Uuid> = engine.games().await.unwrap().iter().map(|g| g.id).collect();
    assert_eq!(order, [second, first]);

    for bad in ["   ", "a\u{7}", &"x".repeat(513)] {
        let refused = engine.set_title(first, bad.to_owned()).await;
        assert_eq!(refused.unwrap_err().code, "game.invalidDetails");
    }
    let missing = engine.set_title(Uuid::new_v4(), "Name".into()).await;
    assert_eq!(missing.unwrap_err().code, "game.notFound");
    engine.shutdown().await;
}
