//! The stats a device computes: the library, the ledger and the achievements, within the caps.

use lapis_domain::{AchievementDefinition, AchievementProgress, CanonicalId, GameEntity};

use super::{current_stats, publish_stats};
use crate::user_documents::link_tests::{at, first_publication, seed_game};
use crate::user_identity::test_support::Dev;

#[tokio::test]
async fn games_are_named_by_canonical_id_and_hidden_or_unplayed_ones_are_left_out() {
    let mut ids = Vec::new();
    let dev = Dev::seeded(|bed| {
        ids.push(seed_game(bed, 1, "providera:100", "Example Game", 3600, 3));
        let hidden = bed.seed(2, |game| {
            game.canonical_id = CanonicalId::parse("providera:200").unwrap();
            game.title = "Hidden Game".to_owned();
            game.user.hidden = true;
            game.playtime.record_session("pc", at(9), 500);
        });
        ids.push(hidden);
        ids.push(seed_game(bed, 3, "providera:300", "Never Played", 0, 4));
        let long = "x".repeat(200);
        ids.push(seed_game(bed, 4, "providera:400", &long, 60, 5));
    })
    .await;
    dev.engine.create_identity().await.unwrap();
    let stats = current_stats(&dev.engine.shared()).unwrap();
    // The hidden game counts for nothing, not even in the total.
    assert_eq!(stats.total_seconds, 3660);
    let named: Vec<_> = stats
        .games
        .iter()
        .map(|g| g.canonical_id.as_str())
        .collect();
    assert_eq!(named, ["providera:100", "providera:400"]);
    assert_eq!(stats.games[0].name, "Example Game");
    assert_eq!(stats.games[1].name.len(), 96);
    assert_eq!(
        stats.games[0].last_played_ms,
        Some(at(3).timestamp_millis())
    );
    // The newest played first.
    assert_eq!(stats.recent, ["providera:400", "providera:100"]);
    let json = serde_json::to_string(&stats).unwrap();
    for id in ids {
        assert!(!json.contains(&id.to_string()), "a local id is in {json}");
    }
}

fn definition(api: &str, percent: Option<f32>) -> AchievementDefinition {
    AchievementDefinition {
        api_name: api.to_owned(),
        name: format!("{api} {}", "n".repeat(100)),
        global_percent: percent,
        ..Default::default()
    }
}

fn unlocked() -> AchievementProgress {
    AchievementProgress {
        unlocked_at: Some(at(2)),
        ..Default::default()
    }
}

#[tokio::test]
async fn achievements_count_and_only_unlocked_rare_ones_are_named_rarest_first() {
    let mut game = None;
    let dev = Dev::seeded(|bed| game = Some(seed_game(bed, 1, "providera:100", "G", 60, 3))).await;
    let game = game.unwrap();
    dev.engine.create_identity().await.unwrap();
    let inner = dev.engine.shared();
    let mut defs: Vec<_> = (1..=7)
        .map(|n| definition(&format!("R{n}"), Some(8.0 - n as f32)))
        .collect();
    defs.push(definition("COMMON", Some(50.0)));
    defs.push(definition("EDGE", Some(15.0)));
    defs.push(definition("LOCKED_RARE", Some(0.5)));
    defs.push(definition("UNKNOWN", None));
    inner.store.set_achievements(game, &defs).unwrap();
    for api in [
        "R1", "R2", "R3", "R4", "R5", "R6", "R7", "COMMON", "EDGE", "UNKNOWN",
    ] {
        inner
            .store
            .record_achievement(game, api, "pc", &unlocked())
            .unwrap();
    }
    let stats = current_stats(&inner).unwrap();
    let one = &stats.games[0];
    let counts = one.achievements.unwrap();
    assert_eq!((counts.unlocked, counts.total), (10, 11));
    // R7 is the rarest (1.0), then R6 (2.0) ...; five at most; the locked one is not named.
    let rare: Vec<_> = one.rare.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(rare, ["R7", "R6", "R5", "R4", "R3"]);
    assert!(
        one.rare
            .iter()
            .all(|r| r.name.len() <= 64 && r.percent < 15.0)
    );
    assert!(one.rare.windows(2).all(|w| w[0].percent <= w[1].percent));
}

#[tokio::test]
async fn a_game_with_no_definitions_has_no_achievements_member() {
    let dev = Dev::seeded(|bed| {
        seed_game(bed, 1, "providera:100", "G", 60, 3);
    })
    .await;
    dev.engine.create_identity().await.unwrap();
    let stats = current_stats(&dev.engine.shared()).unwrap();
    assert!(stats.games[0].achievements.is_none());
    assert!(stats.games[0].rare.is_empty());
}

#[tokio::test]
async fn a_library_over_the_caps_drops_the_least_played_and_keeps_the_total() {
    let dev = Dev::seeded(|bed| {
        let store = bed.store();
        for i in 0..210u64 {
            let canonical = CanonicalId::parse(&format!("providera:{i}")).unwrap();
            let title = format!("{i:03}{}", "n".repeat(93));
            let mut game = GameEntity::new(canonical, title);
            game.playtime.record_session("pc", at(2), 1000 + i);
            store.upsert_game(&game).unwrap();
        }
    })
    .await;
    dev.engine.create_identity().await.unwrap();
    let stats = current_stats(&dev.engine.shared()).unwrap();
    let all: u64 = (0..210u64).map(|i| 1000 + i).sum();
    assert_eq!(stats.total_seconds, all);
    assert!(stats.games.len() < 200, "{}", stats.games.len());
    assert!(stats.to_payload().unwrap().len() <= 25_000);
    // The most played come first and the least played are the ones that went.
    assert_eq!(stats.games[0].seconds, 1209);
    assert!(stats.games.windows(2).all(|w| w[0].seconds >= w[1].seconds));
    assert!(stats.recent.len() <= 10);
}

#[tokio::test]
async fn nothing_is_published_without_an_identity() {
    let dev = Dev::new().await;
    assert!(!publish_stats(&dev.engine.shared()).unwrap());
    assert!(dev.engine.shared().documents.published().1.is_none());
}

#[tokio::test]
async fn stats_are_published_signed_and_kept_once_the_identity_is_ready() {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    // The publisher's own first pass, so that it cannot run between the calls below.
    first_publication(&dev.engine).await;
    let inner = dev.engine.shared();
    seed_game(&dev.bed, 300, "providera:300", "Another Game", 60, 3);
    assert!(publish_stats(&inner).unwrap());
    let (_, stats) = inner.documents.published();
    assert!(stats.unwrap().total_seconds > 0);
    assert!(!inner.documents.published_envelopes().is_empty());
}
