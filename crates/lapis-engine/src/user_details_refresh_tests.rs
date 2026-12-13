use std::fs;
use std::sync::Arc;

use crate::test_refresh::{Describers, FILES, bare, full_answer, game, open};
use crate::test_support::Bed;
use crate::{ArtworkRequest, MediaOverrideInput, RefreshOptions, UserDetailsInput};

fn user_files(bed: &Bed, id: uuid::Uuid) -> Vec<String> {
    let folder = bed.path(&format!("data/media/{id}/user"));
    let mut names: Vec<String> = fs::read_dir(folder)
        .map(|rd| {
            rd.map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[tokio::test]
async fn a_refresh_never_touches_user_details() {
    let bed = Bed::new();
    let id = bed.seed(70, bare);
    bed.put("art/mine.png", "mine");
    let sidecars = Arc::new(Describers::default());
    let engine = open(&bed, &sidecars).await;
    let input = UserDetailsInput {
        favorite: true,
        genres: Some(vec!["Mine".into()]),
        cover: Some(MediaOverrideInput::File {
            source: bed.path("art/mine.png"),
        }),
        ..Default::default()
    };
    let set = engine.set_user_details(id, input).await.unwrap();
    let files = user_files(&bed, id);
    assert_eq!(files.len(), 1);
    let before = serde_json::to_string(&set.user).unwrap();

    for replace in [false, true] {
        sidecars.answer(full_answer(), FILES);
        let options = RefreshOptions {
            replace,
            language: None,
        };
        engine.refresh_metadata(id, options).await.unwrap();

        let found = game(&engine, id).await;
        assert_eq!(serde_json::to_string(&found.user).unwrap(), before);
        assert_eq!(found.title, "Game 70");
        assert_eq!(found.metadata.description.as_deref(), Some("Theirs"));
        assert_eq!(found.effective.genres, ["Mine"]);
        assert_eq!(user_files(&bed, id), files);
    }
    engine.shutdown().await;
}

#[tokio::test]
async fn set_artwork_leaves_user_files_alone() {
    let bed = Bed::new();
    let id = bed.game(70);
    bed.put("art/mine.png", "mine");
    let (engine, _) = bed.open().await;
    let input = UserDetailsInput {
        icon: Some(MediaOverrideInput::File {
            source: bed.path("art/mine.png"),
        }),
        ..Default::default()
    };
    let set = engine.set_user_details(id, input).await.unwrap();

    let empty = ArtworkRequest {
        images: Vec::new(),
        logo_position: None,
    };
    engine.set_artwork(id, empty).await.unwrap();

    assert_eq!(user_files(&bed, id).len(), 1);
    assert_eq!(game(&engine, id).await.user, set.user);
    engine.shutdown().await;
}
