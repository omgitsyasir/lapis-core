use std::path::{Path, PathBuf};

use lapis_domain::ArtworkKind;
use serde_json::{Value, json};

use super::*;
use crate::test_ipc::{Client, Rig};
use crate::{AchievementInput, AchievementReport, ArtworkInput};

fn input(api_name: &str) -> AchievementInput {
    AchievementInput {
        api_name: api_name.to_owned(),
        name: format!("Name of {api_name}"),
        ..Default::default()
    }
}

fn art(source: PathBuf) -> ArtworkInput {
    ArtworkInput {
        kind: ArtworkKind::Icon,
        source: Some(source),
        thumb_source: None,
        remote_url: None,
        thumb_url: None,
        stream_url: None,
        stream_kind: None,
        sort_order: 0,
        title: None,
    }
}

async fn told(engine: &LapisEngine, client: &mut Client, game: Uuid, api_name: &str) -> Value {
    let report = AchievementReport {
        api_name: api_name.to_owned(),
        ..Default::default()
    };
    engine.unlock_achievement(game, report).await.unwrap();
    client.told("achievementUnlocked").await["params"].clone()
}

#[tokio::test]
async fn a_running_game_is_told_what_is_stored_about_an_unlock() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    rig.bed.put("art/one.png", "picture");
    let engine = rig.open().await;
    let full = AchievementInput {
        description: Some("Do the thing".into()),
        global_percent: Some(3.0),
        icon: Some(art(rig.bed.path("art/one.png"))),
        ..input("FULL")
    };
    let defined = vec![full, input("PLAIN")];
    engine.set_achievements(game, defined).await.unwrap();
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;

    let full = told(&engine, &mut client, game, "FULL").await;
    assert_eq!(full["name"], "Name of FULL");
    assert_eq!(full["description"], "Do the thing");
    assert_eq!(full["rarity"], "UltraRare");
    let icon = Path::new(full["iconPath"].as_str().unwrap());
    assert!(icon.is_absolute() && icon.is_file(), "{icon:?}");
    assert!(icon.starts_with(engine.media_root()));
    assert!(full["unlockedAt"].is_string());

    let plain = told(&engine, &mut client, game, "PLAIN").await;
    let members: Vec<_> = plain.as_object().unwrap().keys().collect();
    assert_eq!(members, ["apiName", "name", "unlockedAt"]);

    let unknown = told(&engine, &mut client, game, "UNKNOWN").await;
    let members: Vec<_> = unknown.as_object().unwrap().keys().collect();
    assert_eq!(members, ["apiName", "unlockedAt"]);

    rig.exit(70);
    engine.shutdown().await;
}

fn with_icon(local: &str) -> AchievementDefinition {
    let mut icon = ArtworkImage::new(ArtworkKind::Icon);
    icon.local_path = Some(local.to_owned());
    AchievementDefinition {
        icon: Some(icon),
        ..Default::default()
    }
}

#[test]
fn only_a_file_under_the_media_folder_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let media = dir.path().join("media");
    fs::create_dir_all(media.join("game")).unwrap();
    fs::write(media.join("game/a.png"), "a").unwrap();
    fs::write(dir.path().join("secret.png"), "s").unwrap();
    let path = |local: &str| describe(&with_icon(local), &media).icon_path;

    assert!(path("game/a.png").is_some());
    let outside = dir.path().join("secret.png");
    for refused in [
        outside.to_str().unwrap(),
        "../secret.png",
        "game/../../secret.png",
        "game/missing.png",
        "game",
        "",
    ] {
        assert_eq!(path(refused), None, "{refused}");
    }

    // The thumbnail comes first.
    fs::write(media.join("game/thumb.png"), "t").unwrap();
    let mut definition = with_icon("game/a.png");
    definition.icon.as_mut().unwrap().thumb_path = Some("game/thumb.png".into());
    let told = describe(&definition, &media).icon_path.unwrap();
    assert!(told.ends_with("thumb.png"), "{told}");
}

#[test]
fn long_texts_are_cut_between_characters_and_empty_ones_left_out() {
    let definition = AchievementDefinition {
        name: "é".repeat(200),
        description: Some("€".repeat(40_000)),
        ..Default::default()
    };
    let told = describe(&definition, Path::new("media"));
    assert_eq!(told.name.unwrap(), "é".repeat(128));
    let description = told.description.unwrap();
    assert_eq!(description, "€".repeat(341));
    let line = json!({"description": description}).to_string();
    assert!(line.len() < 65536);

    let empty = AchievementDefinition {
        description: Some(String::new()),
        ..Default::default()
    };
    assert_eq!(describe(&empty, Path::new("media")), Default::default());
}
