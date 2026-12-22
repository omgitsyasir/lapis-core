use chrono::TimeZone;
use lapis_domain::ArtworkKind;
use serde_json::json;

use super::*;
use crate::test_ipc::{Client, Rig};
use crate::{AchievementInput, AchievementReport, ArtworkInput, ArtworkRequest};

fn at(day: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, day, 0, 0, 0).unwrap()
}

#[tokio::test]
async fn a_run_hears_how_long_it_has_played() {
    let rig = Rig::new();
    let game = rig.bed.seed(70, |g| {
        g.playtime.record_session("another-device", at(1), 3600);
    });
    let engine = rig.open().await;
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;

    let answer = client.call("sessionInfo", json!({})).await;
    let info = &answer["result"];
    let started = info["startedAt"].as_str().unwrap();
    assert!(DateTime::parse_from_rfc3339(started).is_ok(), "{answer}");
    let played = info["playtimeSeconds"].as_u64().unwrap();
    assert!(played < 60, "{answer}");
    assert_eq!(info["totalPlaytimeSeconds"].as_u64(), Some(3600 + played));
    assert_eq!(info["gameName"], "Game 70");
    assert!(info.get("gameIconPath").is_none(), "{answer}");
    let wrong = client.call("sessionInfo", json!([])).await;
    assert_eq!(wrong["error"]["code"], -32602);

    rig.exit(70);
    client.rest().await;
    crate::test_poll::eventually("the session to end", || async {
        let ended = engine.inner().store.list_open_sessions().unwrap();
        ended.is_empty()
    })
    .await;
    let over = session_info(&engine, game).await;
    assert_eq!(over, Err(Refusal::RUN_OVER));
    engine.shutdown().await;
}

#[tokio::test]
async fn session_info_carries_the_cached_game_icon_path() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    rig.bed.put("art/icon.png", "png");
    let engine = rig.open().await;
    let request = ArtworkRequest {
        images: vec![ArtworkInput {
            kind: ArtworkKind::Icon,
            source: Some(rig.bed.path("art/icon.png")),
            thumb_source: None,
            remote_url: None,
            thumb_url: None,
            stream_url: None,
            stream_kind: None,
            title: None,
            sort_order: 0,
        }],
        logo_position: None,
    };
    let artwork = engine.set_artwork(game, request).await.unwrap().artwork;
    let local = artwork.first(ArtworkKind::Icon).unwrap().local_path.clone();
    let expected = engine.media_root().join(local.unwrap_or_default());
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;
    let answer = client.call("sessionInfo", json!({})).await;
    assert_eq!(
        answer["result"]["gameIconPath"].as_str(),
        Some(expected.to_string_lossy().as_ref()),
        "{answer}"
    );
    rig.exit(70);
    engine.shutdown().await;
}

#[tokio::test]
async fn the_time_of_an_open_session_is_counted_like_its_end() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let store = &engine.inner().store;
    let session = store.start_session(game, "pc", at(2)).unwrap();
    let info = session_of(engine.inner(), game, at(2) + TimeDelta::seconds(90))
        .unwrap()
        .unwrap();
    assert_eq!(info.playtime_seconds, 90);
    assert_eq!(info.total_playtime_seconds, 90);
    assert_eq!(info.started_at, "2026-01-02T00:00:00Z");
    store
        .end_session(session.id, at(2) + TimeDelta::seconds(90))
        .unwrap();
    assert_eq!(session_of(engine.inner(), game, at(3)).unwrap(), None);
    engine.shutdown().await;
}

#[tokio::test]
async fn the_summary_counts_and_lists_the_latest_and_what_is_under_way() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    let defined = (0..15).map(|n| AchievementInput {
        api_name: format!("A{n:02}"),
        name: format!("Name {n}"),
        ..Default::default()
    });
    let mut defined: Vec<_> = defined.collect();
    defined.push(AchievementInput {
        api_name: "P".into(),
        name: "Name P".into(),
        ..Default::default()
    });
    engine.set_achievements(game, defined).await.unwrap();
    for n in 0..12 {
        let report = AchievementReport {
            api_name: format!("A{n:02}"),
            unlocked_at: Some(at(n + 1)),
            ..Default::default()
        };
        engine.unlock_achievement(game, report).await.unwrap();
    }
    for (api_name, current, max) in [("A13", 2, 5), ("P", 1, 3), ("A14", 0, 0)] {
        let report = AchievementReport {
            api_name: api_name.into(),
            current: Some(current),
            max: Some(max).filter(|max| *max > 0),
            ..Default::default()
        };
        let _ = engine.unlock_achievement(game, report).await;
    }
    let run = rig.launch(&engine, game).await;
    let mut client = Client::hello(&run).await;

    let answer = client.call("achievementSummary", json!({})).await;
    let summary = &answer["result"];
    assert_eq!(summary["unlocked"], 12, "{answer}");
    assert_eq!(summary["total"], 16);
    let recent = summary["recent"].as_array().unwrap();
    assert_eq!(recent.len(), 10);
    assert_eq!(recent[0]["apiName"], "A11");
    assert_eq!(recent[0]["name"], "Name 11");
    assert_eq!(recent[0]["unlockedAt"], "2026-01-12T00:00:00Z");
    assert_eq!(recent[9]["apiName"], "A02");
    let in_progress = &summary["inProgress"];
    let want = json!([
        {"apiName": "A13", "name": "Name 13", "current": 2, "max": 5},
        {"apiName": "P", "name": "Name P", "current": 1, "max": 3},
    ]);
    assert_eq!(in_progress, &want, "{answer}");
    rig.exit(70);
    engine.shutdown().await;
}
