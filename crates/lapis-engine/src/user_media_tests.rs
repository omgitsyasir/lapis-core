use std::fs;
use std::path::PathBuf;

use lapis_domain::MediaOverride;
use uuid::Uuid;

use crate::test_support::Bed;
use crate::{
    LapisEngine, MediaOverrideInput as Input, ScreenshotInput, TrailerInput, UserDetailsInput,
};

fn file(bed: &Bed, name: &str) -> Input {
    Input::File {
        source: bed.path(name),
    }
}

fn url(url: &str) -> Input {
    Input::Url { url: url.into() }
}

fn stored(path: &Option<MediaOverride>) -> Input {
    match path {
        Some(MediaOverride::Local { path, .. }) => Input::Stored { path: path.clone() },
        other => panic!("not a local copy: {other:?}"),
    }
}

fn shot(full: Input) -> ScreenshotInput {
    ScreenshotInput { full, thumb: None }
}

fn user_files(engine: &LapisEngine, id: Uuid) -> usize {
    let folder: PathBuf = engine.media_root().join(id.to_string()).join("user");
    fs::read_dir(folder).map_or(0, |entries| entries.count())
}

fn seed(bed: &Bed) {
    for name in ["logo", "shot", "poster"] {
        bed.put(&format!("art/{name}.png"), name);
    }
}

fn first_input(bed: &Bed) -> UserDetailsInput {
    UserDetailsInput {
        logo: Some(file(bed, "art/logo.png")),
        screenshots: Some(vec![
            shot(file(bed, "art/shot.png")),
            shot(url("https://example.invalid/s.png")),
        ]),
        trailers: Some(vec![TrailerInput {
            poster: Some(file(bed, "art/poster.png")),
            mp4: Some("https://example.invalid/t.mp4".into()),
            ..Default::default()
        }]),
        ..Default::default()
    }
}

#[tokio::test]
async fn media_is_copied_kept_by_stored_path_and_pruned() {
    let bed = Bed::new();
    seed(&bed);
    let id = bed.game(70);
    let (engine, _) = bed.open().await;

    let game = engine
        .set_user_details(id, first_input(&bed))
        .await
        .unwrap();

    let user = &game.user;
    let prefix = format!("{id}/user/");
    let local = |m: &Option<MediaOverride>| match m {
        Some(MediaOverride::Local { path, .. }) => path.clone(),
        other => panic!("{other:?}"),
    };
    assert!(local(&user.logo).starts_with(&prefix));
    let shots = user.screenshots.as_ref().unwrap();
    assert!(local(&Some(shots[0].full.clone())).starts_with(&prefix));
    assert!(matches!(&shots[1].full, MediaOverride::Remote { .. }));
    let trailer = &user.trailers.as_ref().unwrap()[0];
    assert!(local(&trailer.poster).starts_with(&prefix));
    assert_eq!(user_files(&engine, id), 3);
    let eff = &game.effective;
    assert!(eff.logo.is_some() && eff.screenshots.len() == 2);
    assert_eq!(
        eff.trailers[0].mp4.as_deref(),
        Some("https://example.invalid/t.mp4")
    );

    // Sending the stored paths again keeps the copies.
    let again = UserDetailsInput {
        logo: Some(stored(&user.logo)),
        screenshots: Some(vec![
            shot(stored(&Some(shots[0].full.clone()))),
            shot(url("https://example.invalid/s.png")),
        ]),
        trailers: Some(vec![TrailerInput {
            poster: Some(stored(&trailer.poster)),
            mp4: Some("https://example.invalid/t.mp4".into()),
            ..Default::default()
        }]),
        ..Default::default()
    };
    let kept = engine.set_user_details(id, again).await.unwrap();
    assert_eq!(kept.user, game.user);
    assert_eq!(user_files(&engine, id), 3);

    // Dropping the screenshots removes their copy and nothing else.
    let fewer = UserDetailsInput {
        logo: Some(stored(&kept.user.logo)),
        screenshots: None,
        trailers: Some(vec![TrailerInput {
            poster: Some(stored(&trailer.poster)),
            mp4: Some("https://example.invalid/t.mp4".into()),
            ..Default::default()
        }]),
        ..Default::default()
    };
    let pruned = engine.set_user_details(id, fewer).await.unwrap();
    assert!(pruned.user.screenshots.is_none());
    assert_eq!(user_files(&engine, id), 2);
    engine.shutdown().await;
}

#[tokio::test]
async fn unknown_stored_paths_and_keep_in_a_list_are_refused() {
    let bed = Bed::new();
    seed(&bed);
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let before = engine.game(id).await.unwrap().unwrap();
    let unknown = Input::Stored {
        path: format!("{id}/user/{}.png", "0".repeat(64)),
    };

    let inputs = [
        UserDetailsInput {
            logo: Some(unknown.clone()),
            ..Default::default()
        },
        UserDetailsInput {
            screenshots: Some(vec![shot(unknown)]),
            ..Default::default()
        },
        UserDetailsInput {
            screenshots: Some(vec![shot(Input::Keep)]),
            ..Default::default()
        },
        UserDetailsInput {
            trailers: Some(vec![TrailerInput {
                poster: Some(Input::Keep),
                mp4: Some("https://example.invalid/t.mp4".into()),
                ..Default::default()
            }]),
            ..Default::default()
        },
    ];
    for input in inputs {
        let input = UserDetailsInput {
            cover: Some(file(&bed, "art/logo.png")),
            ..input
        };
        let refused = engine.set_user_details(id, input).await.unwrap_err();
        assert_eq!(refused.code, "game.invalidDetails");
    }
    assert_eq!(engine.game(id).await.unwrap().unwrap(), before);
    assert_eq!(user_files(&engine, id), 0);
    engine.shutdown().await;
}
