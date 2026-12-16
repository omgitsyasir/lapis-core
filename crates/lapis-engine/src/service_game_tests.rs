//! `getGame`: every member, and what is absent when there is nothing to say.

use chrono::{TimeZone, Utc};
use lapis_domain::{
    AchievementDefinition, AchievementProgress, ArtworkImage, ArtworkKind, CanonicalId, GameEntity,
    GameLink,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::test_service::{Rig, SVC};
use crate::test_support::{Bed, wait_until};

const GAME: Uuid = Uuid::from_u128(0x70);
const BARE: Uuid = Uuid::from_u128(0x71);

fn definition(api_name: &str) -> AchievementDefinition {
    AchievementDefinition {
        api_name: api_name.to_owned(),
        name: api_name.to_owned(),
        ..Default::default()
    }
}

/// A game with details, a user link, artwork, two achievements (one unlocked) and a played
/// session, and a bare one; the extension's own and another's settings for the first.
fn seed(bed: &Bed) {
    let store = bed.store();
    let mut game = GameEntity::new(CanonicalId::parse("example:70").unwrap(), "Atlas Quest");
    game.id = GAME;
    game.metadata.sort_title = Some("Quest, Atlas".into());
    game.metadata.platforms = vec!["Windows".into(), "Linux".into()];
    game.metadata.collections = vec!["Favourites".into()];
    game.metadata.tags = vec!["puzzle".into()];
    game.metadata.store_url = Some("https://example.invalid/store/70".into());
    game.metadata.website = Some("https://example.invalid/atlas".into());
    game.user.links = vec![GameLink {
        label: "Wiki".into(),
        url: "https://example.invalid/wiki".into(),
    }];
    game.artwork.images = vec![ArtworkImage {
        remote_url: Some("https://example.invalid/cover.png".into()),
        local_path: Some("art/cover.png".into()),
        ..ArtworkImage::new(ArtworkKind::Poster)
    }];
    let started = Utc.timestamp_opt(1_700_000_000, 0).unwrap();
    game.playtime.record_session("this-device", started, 600);
    store.upsert_game(&game).unwrap();
    let list = [definition("A"), definition("B")];
    store.set_achievements(GAME, &list).unwrap();
    let unlocked = AchievementProgress {
        unlocked_at: Some(started),
        ..Default::default()
    };
    store
        .record_achievement(GAME, "A", "this-device", &unlocked)
        .unwrap();
    let own = json!({"region": "de"}).as_object().unwrap().clone();
    store.set_game_extension_settings(GAME, SVC, &own).unwrap();
    let other = json!({"region": "other", "secretish": 1});
    store
        .set_game_extension_settings(GAME, "Other", other.as_object().unwrap())
        .unwrap();

    let mut bare = GameEntity::new(CanonicalId::parse("local:bare").unwrap(), "Bare");
    bare.id = BARE;
    store.upsert_game(&bare).unwrap();
}

async fn rig() -> Rig {
    let rig = Rig::seeded(seed, |m| {
        m["permissions"] = json!(["library"]);
        m["configSchema"] = json!({"type": "object", "properties": {
            "region": {"type": "string", "default": "eu"},
            "mode": {"type": "string", "default": "plain"}}});
        m["gameSettingsSchema"] = json!({"type": "object", "properties": {
            "region": {"type": "string"}}});
    })
    .await;
    wait_until(|| rig.running()).await;
    rig
}

async fn get(rig: &Rig, id: &str, game: Uuid) -> Value {
    rig.sidecar.ask(id, "getGame", json!({"gameId": game}));
    wait_until(|| rig.sidecar.answer_of(id).is_some()).await;
    rig.sidecar.answer_of(id).unwrap()
}

#[tokio::test]
async fn get_game_answers_every_member_of_a_game_with_details() {
    let rig = rig().await;
    let answer = get(&rig, "g", GAME).await;
    let result = &answer["result"];
    assert_eq!(result["gameId"], GAME.to_string());
    assert_eq!(result["title"], "Atlas Quest");
    assert_eq!(result["sortTitle"], "Quest, Atlas");
    assert_eq!(result["platform"], "Windows");
    assert_eq!(result["tags"], json!(["puzzle"]));
    assert_eq!(result["collections"], json!(["Favourites"]));
    assert_eq!(
        result["links"],
        json!([
            {"kind": "store", "url": "https://example.invalid/store/70"},
            {"kind": "website", "url": "https://example.invalid/atlas"},
            {"kind": "other", "label": "Wiki", "url": "https://example.invalid/wiki"},
        ])
    );
    assert_eq!(result["providerIds"], json!({"example": "70"}));
    let cover = &result["artwork"]["cover"];
    assert_eq!(cover["url"], "https://example.invalid/cover.png");
    let path = std::path::PathBuf::from(cover["path"].as_str().unwrap());
    assert!(path.is_absolute() && path.ends_with("art/cover.png"));
    assert!(path.starts_with(rig.engine.media_root()));
    assert_eq!(result["playtime"]["totalSeconds"], 600);
    assert_eq!(result["playtime"]["sessionCount"], 1);
    assert_eq!(result["playtime"]["lastPlayedAtMs"], 1_700_000_000_000_i64);
    assert_eq!(result["achievements"], json!({"unlocked": 1, "total": 2}));
    assert_eq!(result["device"]["deviceId"], rig.engine.shared().device_id);
    assert!(result["device"]["name"].is_string());
}

#[tokio::test]
async fn members_with_nothing_to_say_are_absent_and_never_null() {
    let rig = rig().await;
    let answer = get(&rig, "b", BARE).await;
    let result = answer["result"].as_object().unwrap();
    for name in ["sortTitle", "platform"] {
        assert!(!result.contains_key(name), "{name}");
    }
    assert_eq!(result["links"], json!([]));
    assert_eq!(result["artwork"], json!({}));
    assert_eq!(result["providerIds"], json!({}));
    assert_eq!(
        result["playtime"],
        json!({"totalSeconds": 0, "sessionCount": 0})
    );
    assert_eq!(result["achievements"], json!({"unlocked": 0, "total": 0}));
    assert!(result.values().all(|v| !v.is_null()));
}

#[tokio::test]
async fn settings_are_the_callers_effective_settings_only() {
    let rig = rig().await;
    let settings = get(&rig, "s", GAME).await["result"]["settings"].clone();
    assert_eq!(settings, json!({"region": "de", "mode": "plain"}));
    let bare = get(&rig, "t", BARE).await["result"]["settings"].clone();
    assert_eq!(bare, json!({"region": "eu", "mode": "plain"}));
}

#[tokio::test]
async fn an_unknown_game_is_game_not_found() {
    let rig = rig().await;
    let answer = get(&rig, "n", Uuid::from_u128(0xdead)).await;
    assert_eq!(answer["error"]["data"]["code"], "game.notFound");
}

#[tokio::test]
async fn get_presence_text_answers_null_when_no_provider_has_texts() {
    let rig = rig().await;
    let params = json!({"gameId": GAME, "language": "de"});
    rig.sidecar.ask("p", "getPresenceText", params);
    wait_until(|| rig.sidecar.answer_of("p").is_some()).await;
    let answer = rig.sidecar.answer_of("p").unwrap();
    assert_eq!(answer["result"], Value::Null);
    assert!(answer.get("error").is_none());
}
