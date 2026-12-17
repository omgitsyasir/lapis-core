//! When the presence and the stats go out: on paused time, the sink a recorder.

use std::sync::Arc;
use std::time::Duration;

use super::sink::Audience;
use crate::test_remote::{run_for, run_until, settle};
use crate::test_support::request;
use crate::user_documents::link_tests::{Recorder, seed_game};
use crate::user_identity::test_support::Dev;
use crate::{EngineEvent, LapisEngine};

const SECOND: Duration = Duration::from_secs(1);

fn presences(recorder: &Recorder) -> usize {
    recorder.count(&Audience::Friends, "presence")
}

fn stats(recorder: &Recorder) -> usize {
    recorder.count(&Audience::Friends, "stats")
}

/// A device with a game, a recorder as its sink and an identity, quiet for two minutes: both
/// documents may go out at once again.
async fn quiet() -> (Dev, Arc<Recorder>, uuid::Uuid) {
    let mut game = None;
    let dev = Dev::seeded(|bed| {
        game = Some(seed_game(bed, 100, "providera:100", "Example Game", 60, 3));
    })
    .await;
    let recorder = Recorder::new();
    dev.engine.shared().documents.attach_sink(recorder.clone());
    dev.engine.create_identity().await.unwrap();
    run_for(Duration::from_secs(120)).await;
    recorder.clear();
    (dev, recorder, game.unwrap())
}

/// Another played game: the stats say something new from now on.
fn play_another(dev: &Dev, app: u64) {
    let canonical = format!("providera:{app}");
    seed_game(&dev.bed, app, &canonical, "Another Game", 60, 3);
}

async fn set_private(engine: &LapisEngine, game: uuid::Uuid, private: bool) {
    let change = [("private".to_owned(), Some(private.to_string()))].into();
    engine.set_run_attributes(game, change).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn presence_and_stats_are_published_when_the_identity_is_ready_and_not_before() {
    let dev = Dev::new().await;
    let recorder = Recorder::new();
    dev.engine.shared().documents.attach_sink(recorder.clone());
    run_for(Duration::from_secs(20 * 60)).await;
    assert!(recorder.sent().is_empty(), "{:?}", recorder.sent().len());

    dev.engine.create_identity().await.unwrap();
    run_for(2 * SECOND).await;
    assert_eq!(presences(&recorder), 1);
    assert_eq!(stats(&recorder), 1);
    // No offline document, ever: those are the only kinds there are.
    assert!(recorder.sent().iter().all(|out| {
        matches!(
            crate::user_documents::link_tests::kind_of_message(out).as_str(),
            "presence" | "stats"
        )
    }));
}

#[tokio::test(start_paused = true)]
async fn a_start_and_an_exit_publish_at_once_and_a_burst_publishes_twice() {
    let (dev, recorder, game) = quiet().await;
    dev.engine.launch(request(game)).await.unwrap();
    settle().await;
    run_for(SECOND).await;
    // The leading edge: at once, not after a pause.
    assert_eq!(presences(&recorder), 1);
    assert_eq!(stats(&recorder), 0);

    // Three more changes within four seconds: one trailing publication, after the pause.
    set_private(&dev.engine, game, true).await;
    run_for(SECOND).await;
    set_private(&dev.engine, game, false).await;
    run_for(SECOND).await;
    set_private(&dev.engine, game, true).await;
    run_for(SECOND).await;
    assert_eq!(presences(&recorder), 1, "not again within 5 s");
    run_for(3 * SECOND).await;
    assert_eq!(presences(&recorder), 2, "one trailing publication");
    run_for(30 * SECOND).await;
    assert_eq!(presences(&recorder), 2);

    set_private(&dev.engine, game, false).await;
    run_for(SECOND).await;
    assert_eq!(presences(&recorder), 3);

    // The exit: presence once the pause is over, stats at once (none for a minute).
    dev.bed.runner.exit(0);
    assert!(run_until(Duration::from_secs(20), || async { stats(&recorder) == 1 }).await);
    run_for(5 * SECOND).await;
    assert_eq!(presences(&recorder), 4);
    assert_eq!(stats(&recorder), 1);
    let (presence, _) = dev.engine.shared().documents.published();
    assert_eq!(presence.unwrap().state, lapis_domain::PresenceState::Online);
}

#[tokio::test(start_paused = true)]
async fn ten_achievement_unlocks_within_a_minute_make_at_most_two_stats() {
    let (dev, recorder, game) = quiet().await;
    let inner = dev.engine.shared();
    for n in 0..10 {
        play_another(&dev, 200 + n);
        inner.publish(EngineEvent::AchievementUnlocked {
            game_id: game,
            api_name: format!("A{n}"),
            unlocked_at: chrono::Utc::now(),
            source: None,
        });
        run_for(2 * SECOND).await;
    }
    run_for(Duration::from_secs(90)).await;
    // The leading edge and one trailing one a minute after it.
    assert_eq!(stats(&recorder), 2);
    assert_eq!(presences(&recorder), 0);
}

#[tokio::test(start_paused = true)]
async fn a_merge_that_changed_games_marks_the_stats() {
    let (dev, recorder, _) = quiet().await;
    play_another(&dev, 200);
    dev.engine.shared().documents.mark_stats_dirty();
    run_for(2 * SECOND).await;
    assert_eq!(stats(&recorder), 1);
    assert_eq!(presences(&recorder), 0);
}

#[tokio::test(start_paused = true)]
async fn every_fifteen_minutes_both_are_published_again() {
    let dev = Dev::new().await;
    let recorder = Recorder::new();
    dev.engine.shared().documents.attach_sink(recorder.clone());
    dev.engine.create_identity().await.unwrap();
    run_for(2 * SECOND).await;
    assert_eq!(presences(&recorder), 1);
    // Three timers in 45 minutes, and the first one.
    run_for(Duration::from_secs(45 * 60)).await;
    assert_eq!(presences(&recorder), 4);
    assert_eq!(stats(&recorder), 4);
}

#[tokio::test(start_paused = true)]
async fn a_lagged_receiver_marks_both_instead_of_dying() {
    let (dev, recorder, _) = quiet().await;
    let inner = dev.engine.shared();
    play_another(&dev, 200);
    // More than the backlog, with the task never getting a turn.
    for _ in 0..600 {
        inner.publish(EngineEvent::DevicesChanged);
    }
    run_for(2 * SECOND).await;
    // Both were looked at again; the presence says nothing new.
    assert_eq!(presences(&recorder), 0);
    assert_eq!(stats(&recorder), 1);
    assert!(!inner.documents.publisher_finished());
}

#[tokio::test(start_paused = true)]
async fn shutdown_stops_the_publisher_and_nothing_goes_out_after() {
    let (dev, recorder, _) = quiet().await;
    let inner = dev.engine.shared();
    assert!(!inner.documents.publisher_finished());
    dev.engine.shutdown().await;
    assert!(
        run_until(Duration::from_secs(5), || async {
            inner.documents.publisher_finished()
        })
        .await
    );
    inner.documents.mark_presence_dirty();
    inner.documents.mark_stats_dirty();
    run_for(Duration::from_secs(20 * 60)).await;
    assert!(recorder.sent().is_empty(), "{}", recorder.sent().len());
}
