//! `my_documents` once a run is over: the stats the publisher made of the ledger.

use std::time::Duration;

use crate::test_remote::{run_for, run_until};
use crate::test_support::request;
use crate::user_documents::link_tests::{at, seed_game};
use crate::user_identity::test_support::Dev;

#[tokio::test(start_paused = true)]
async fn after_a_finished_run_the_stats_name_the_game_by_canonical_id_only() {
    let (mut shown, mut hidden) = (None, None);
    let dev = Dev::seeded(|bed| {
        shown = Some(seed_game(
            bed,
            100,
            "providera:100",
            "Example Game",
            3600,
            3,
        ));
        hidden = Some(bed.seed(200, |game| {
            game.canonical_id = lapis_domain::CanonicalId::parse("providera:200").unwrap();
            game.title = "Secret Game".to_owned();
            game.user.hidden = true;
            game.playtime.record_session("pc", at(4), 900);
        }));
    })
    .await;
    let (shown, hidden) = (shown.unwrap(), hidden.unwrap());
    dev.engine.create_identity().await.unwrap();
    run_for(Duration::from_secs(70)).await;

    dev.engine.launch(request(shown)).await.unwrap();
    run_for(Duration::from_secs(2)).await;
    dev.bed.runner.exit(0);
    // The exit publishes the stats of what the ledger says now.
    let ledger = |inner: &crate::engine::Inner| {
        inner
            .store
            .game(shown)
            .unwrap()
            .unwrap()
            .playtime
            .total_seconds()
    };
    let inner = dev.engine.shared();
    assert!(
        run_until(Duration::from_secs(120), || async {
            inner.launcher.live_runs().is_empty()
                && inner
                    .documents
                    .published()
                    .1
                    .is_some_and(|s| s.total_seconds >= ledger(&inner) && s.total_seconds > 0)
        })
        .await
    );
    run_for(Duration::from_secs(5)).await;

    let mine = dev.engine.my_documents().await.unwrap();
    assert_eq!(mine.stats.games.len(), 1);
    assert_eq!(mine.stats.games[0].canonical_id, "providera:100");
    assert_eq!(mine.stats.games[0].seconds, ledger(&inner));
    assert_eq!(mine.stats.total_seconds, ledger(&inner));
    let json = serde_json::to_string(&mine).unwrap();
    assert!(!json.contains(&shown.to_string()) && !json.contains(&hidden.to_string()));
    assert!(!json.contains("Secret Game") && !json.contains("providera:200"));
    let published = mine.published_at_ms.unwrap();
    assert!(published >= mine.stats.issued_at_ms);
    assert_eq!(
        mine.presence.unwrap().state,
        lapis_domain::PresenceState::Online
    );
}
