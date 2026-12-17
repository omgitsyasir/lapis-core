//! What a `Service` is told of runs: who hears, what, and when.

use std::collections::BTreeMap;
use std::time::Duration;

use lapis_domain::AchievementDefinition;
use serde_json::{Number, json};

use crate::EngineEvent;
use crate::test_feed::{ALL, GAME, SECOND, THIRD, feed};
use crate::test_remote::{run_for, run_until, settle};

fn presence(n: u32) -> EngineEvent {
    EngineEvent::RichPresence {
        game_id: GAME,
        platform: "providerA".into(),
        status: Some("In a match".into()),
        fields: BTreeMap::from([("n".to_owned(), n.to_string())]),
    }
}

#[tokio::test(start_paused = true)]
async fn a_launch_and_its_exit_are_told_with_the_run_id_and_times_in_milliseconds() {
    let f = feed("open", &ALL, true, |_| {}).await;
    f.launch(GAME).await;
    // Events reach the service asynchronously: wait for the one under test, not for quiet.
    f.wait_for("runStarted", 1).await;

    let started = f.of("runStarted");
    assert_eq!(started.len(), 1, "{:?}", f.events());
    let started = &started[0];
    assert_eq!(started["gameId"], GAME.to_string());
    assert_eq!(started["runId"], f.run_id(GAME).to_string());
    assert_eq!(started["pids"], json!([std::process::id()]));
    assert!(started["startedAtMs"].as_i64().unwrap() > 1_600_000_000_000);
    assert_eq!(started["attributes"], json!({}));

    f.finish(1).await;
    let ended = &f.of("runEnded")[0];
    assert_eq!(ended["gameId"], GAME.to_string());
    assert_eq!(ended["runId"], started["runId"]);
    assert!(ended["endedAtMs"].as_i64() >= started["startedAtMs"].as_i64());
    assert!(ended["sessionSeconds"].is_u64());
}

#[tokio::test(start_paused = true)]
async fn nothing_is_sent_without_the_library_permission_or_for_a_type_not_listed() {
    let without = feed("open", &ALL, false, |_| {}).await;
    without.launch(GAME).await;
    without.publish(presence(1)).await;
    without.rig.bed.runner.exit(0);
    run_for(Duration::from_secs(2)).await;
    assert!(without.events().is_empty(), "{:?}", without.events());

    let some = feed("open", &["runEnded"], true, |_| {}).await;
    some.launch(GAME).await;
    some.publish(presence(1)).await;
    run_for(Duration::from_secs(1)).await;
    assert!(some.events().is_empty());
    some.finish(1).await;
    assert_eq!(some.events().len(), 1);
    assert_eq!(some.of("runEnded").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_processes_of_a_run_are_told_after_a_change_at_the_poll_not_before() {
    let f = feed("open", &ALL, true, |_| {}).await;
    f.launch(GAME).await;
    let pid = std::process::id();
    f.tree.script(&[pid, 4242]);

    run_for(Duration::from_millis(1500)).await;
    assert!(f.of("runPidsChanged").is_empty());
    let told = run_until(Duration::from_secs(2), || async {
        !f.of("runPidsChanged").is_empty()
    })
    .await;
    assert!(told);
    let first = &f.of("runPidsChanged")[0];
    assert_eq!(first["pids"], json!([pid, 4242]));
    assert_eq!(first["runId"], f.run_id(GAME).to_string());

    // The same set in another order, then an empty answer: nothing.
    f.tree.script(&[4242, pid]);
    run_for(Duration::from_secs(5)).await;
    f.tree.script(&[]);
    run_for(Duration::from_secs(5)).await;
    assert_eq!(f.of("runPidsChanged").len(), 1);
    f.tree.script(&[pid, 7]);
    run_for(Duration::from_secs(3)).await;
    assert_eq!(f.of("runPidsChanged").len(), 2);
}

#[tokio::test(start_paused = true)]
async fn thirty_presence_updates_in_a_second_give_at_most_twenty_sends_and_the_newest_last() {
    let f = feed("open", &ALL, true, |_| {}).await;
    f.launch(GAME).await;
    f.wait_for("runStarted", 1).await;
    for n in 1..=30 {
        f.rig.engine.shared().publish(presence(n));
    }
    settle().await;
    let first = f.events();
    assert_eq!(first[0]["type"], "runStarted");
    assert!(first.len() <= 20, "{}", first.len());

    let newest = run_until(Duration::from_secs(5), || async {
        f.of("richPresence")
            .last()
            .is_some_and(|last| last["fields"] == json!({"n": "30"}))
    })
    .await;
    assert!(newest, "{:?}", f.events());
    let all = f.of("richPresence");
    assert!(all.len() < 30);
    let last = all.last().unwrap();
    assert_eq!(last["fields"], json!({"n": "30"}));
    assert_eq!(last["platform"], "providerA");
    assert_eq!(last["status"], "In a match");
    assert_eq!(last["runId"], f.run_id(GAME).to_string());
}

#[tokio::test(start_paused = true)]
async fn starts_and_ends_of_several_games_are_all_told_in_order() {
    let f = feed("open", &ALL, true, |_| {}).await;
    for game in [GAME, SECOND, THIRD] {
        f.launch(game).await;
    }
    f.finish(3).await;
    let ids = |kind| {
        f.of(kind)
            .iter()
            .map(|e| e["gameId"].clone())
            .collect::<Vec<_>>()
    };
    let games = json!([GAME.to_string(), SECOND.to_string(), THIRD.to_string()]);
    assert_eq!(json!(ids("runStarted")), games);
    assert_eq!(f.of("runEnded").len(), 3);
    let kinds: Vec<_> = f.events().iter().map(|e| e["type"].clone()).collect();
    assert_eq!(
        json!(&kinds[..3]),
        json!(["runStarted", "runStarted", "runStarted"])
    );
}

#[tokio::test(start_paused = true)]
async fn a_game_extension_setting_change_reaches_only_the_extension_it_names() {
    let f = feed("open", &ALL, true, |_| {}).await;
    f.launch(GAME).await;
    let changed = |extension_id: &str| EngineEvent::GameExtensionSettingsChanged {
        game_id: GAME,
        extension_id: extension_id.to_owned(),
    };
    f.publish(changed("Other")).await;
    assert!(f.of("gameExtensionSettingsChanged").is_empty());
    f.publish(changed("relay")).await;
    run_for(Duration::from_millis(500)).await;
    let told = f.of("gameExtensionSettingsChanged");
    assert_eq!(told.len(), 1);
    assert_eq!(told[0]["gameId"], GAME.to_string());
}

#[tokio::test(start_paused = true)]
async fn run_scoped_events_are_sent_only_while_the_game_runs() {
    let named = AchievementDefinition {
        api_name: "A".into(),
        name: "Alpha".into(),
        ..Default::default()
    };
    let f = feed("open", &ALL, true, |bed| {
        bed.store().set_achievements(GAME, &[named]).unwrap();
    })
    .await;
    let unlocked = |api: &str| EngineEvent::AchievementUnlocked {
        game_id: GAME,
        api_name: api.into(),
        unlocked_at: chrono::DateTime::from_timestamp_millis(1_700_000_123_456).unwrap(),
        source: Some("file:json".into()),
    };
    let stats = EngineEvent::StatsUpdated {
        game_id: GAME,
        platform: "providerA".into(),
        stats: BTreeMap::from([("kills".to_owned(), Number::from(3))]),
    };
    let about_run = [
        EngineEvent::GameChanged { game_id: GAME },
        stats.clone(),
        unlocked("A"),
        presence(1),
    ];
    for event in about_run.clone() {
        f.publish(event).await;
    }
    run_for(Duration::from_secs(1)).await;
    assert!(f.events().is_empty(), "{:?}", f.events());

    f.launch(GAME).await;
    f.publish(EngineEvent::GameChanged { game_id: GAME }).await;
    f.publish(stats).await;
    f.publish(unlocked("A")).await;
    f.publish(unlocked("B")).await;
    run_for(Duration::from_secs(2)).await;
    assert_eq!(f.of("gameChanged").len(), 1);
    assert_eq!(f.of("statsUpdated")[0]["stats"], json!({"kills": 3}));
    let unlocks = f.of("achievementUnlocked");
    assert_eq!(unlocks.len(), 2);
    assert_eq!(unlocks[0]["displayName"], "Alpha");
    assert_eq!(unlocks[0]["unlockedAtMs"], 1_700_000_123_456_i64);
    assert_eq!(unlocks[0]["source"], "file:json");
    assert!(unlocks[1].get("displayName").is_none());

    f.finish(1).await;
    let before = f.events().len();
    f.publish(EngineEvent::GameChanged { game_id: GAME }).await;
    run_for(Duration::from_secs(1)).await;
    assert_eq!(f.events().len(), before);
}
