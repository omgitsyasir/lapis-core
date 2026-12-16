use std::fs;
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, Utc};
use lapis_domain::{AchievementSource, DiagnosticFilter};

use crate::test_ipc::{Client, Rig};
use crate::test_support::{Bed, request, until};
use crate::{AchievementInput, AchievementReport, EngineEvent, ExitSummary, LapisEngine};

const RULE: &str = "{InstallDir}/steam_settings/saves/*/achievements.json";
const FILE: &str = "games/70/steam_settings/saves/1/achievements.json";
const UNREADABLE: &str = "achievements.sourceUnreadable";

fn sources() -> Vec<AchievementSource> {
    vec![AchievementSource {
        path: RULE.to_owned(),
        format: "gse".to_owned(),
    }]
}

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(seconds, 0).unwrap()
}

/// Writes in one step, so that no poll reads half a file.
fn replace(bed: &Bed, relative: &str, text: &str) {
    let path = bed.path(relative);
    let staged = bed.path("staged.json");
    fs::write(&staged, text).unwrap();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::rename(staged, path).unwrap();
}

fn unlocked_events(events: &mut tokio::sync::broadcast::Receiver<EngineEvent>) -> Vec<String> {
    let mut found = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let EngineEvent::AchievementUnlocked { api_name, .. } = event {
            found.push(api_name);
        }
    }
    found
}

async fn unlock_time(
    engine: &LapisEngine,
    game: uuid::Uuid,
    api_name: &str,
) -> Option<DateTime<Utc>> {
    let all = engine.achievements(game).await.unwrap();
    let found = all.into_iter().find(|a| a.definition.api_name == api_name);
    found.and_then(|a| a.progress.unlocked_at)
}

#[tokio::test]
async fn the_exit_read_merges_the_earliest_unlocks() {
    let bed = Bed::new();
    let id = bed.seed(70, |game| game.achievement_sources = sources());
    let (engine, _) = bed.open().await;
    let inputs = ["A", "B", "C"].map(|name| AchievementInput {
        api_name: name.into(),
        name: name.into(),
        ..Default::default()
    });
    engine.set_achievements(id, inputs.to_vec()).await.unwrap();
    for (name, seconds) in [("A", 1_700_000_100), ("B", 1_700_000_500)] {
        let report = AchievementReport {
            api_name: name.into(),
            unlocked_at: Some(at(seconds)),
            ..Default::default()
        };
        engine.unlock_achievement(id, report).await.unwrap();
    }
    let mut events = engine.subscribe();

    engine.launch(request(id)).await.unwrap();
    replace(
        &bed,
        FILE,
        r#"{"A": {"earned": true, "earned_time": 1700000300},
            "B": {"earned": true, "earned_time": 1700000200},
            "C": {"earned": true, "earned_time": 1700000400},
            "D": {"earned": false}}"#,
    );
    bed.runner.exit(0);
    let unlocked = until(&mut events, |e| {
        matches!(e, EngineEvent::AchievementUnlocked { .. })
    })
    .await;
    let Some(EngineEvent::AchievementUnlocked {
        api_name, source, ..
    }) = unlocked.last()
    else {
        panic!("{unlocked:?}");
    };
    assert_eq!(
        (api_name.as_str(), source.as_deref()),
        ("C", Some("file:gse"))
    );

    assert_eq!(unlock_time(&engine, id, "A").await, Some(at(1_700_000_100)));
    assert_eq!(unlock_time(&engine, id, "B").await, Some(at(1_700_000_200)));
    assert_eq!(unlock_time(&engine, id, "C").await, Some(at(1_700_000_400)));
    assert_eq!(unlock_time(&engine, id, "D").await, None);
    engine.shutdown().await;
    assert!(unlocked_events(&mut events).is_empty());
}

#[tokio::test]
async fn an_unlock_written_while_running_is_announced_once() {
    let rig = Rig::new();
    let id = rig
        .bed
        .seed(70, |game| game.achievement_sources = sources());
    let mut config = rig.config();
    config.achievement_poll = Duration::from_millis(50);
    let engine = LapisEngine::open(config).await.unwrap().0;
    let mut events = engine.subscribe();
    let run = rig.launch(&engine, id).await;
    let mut client = Client::hello(&run).await;

    replace(
        &rig.bed,
        FILE,
        r#"{"X": {"earned": true, "earned_time": 1700000000}}"#,
    );

    let told = client.told("achievementUnlocked").await;
    assert_eq!(told["params"]["apiName"], "X");
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::AchievementUnlocked { .. })
    })
    .await;
    let Some(EngineEvent::AchievementUnlocked {
        source,
        unlocked_at,
        ..
    }) = seen.last()
    else {
        panic!("{seen:?}");
    };
    assert_eq!(source.as_deref(), Some("file:gse"));
    assert_eq!(*unlocked_at, at(1_700_000_000));

    // Read again, with nothing new unlocked.
    tokio::time::sleep(Duration::from_millis(200)).await;
    replace(
        &rig.bed,
        FILE,
        r#"{"X": {"earned": true, "earned_time": 1700000000}, "Y": {"earned": false}}"#,
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    rig.exit(70);
    until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;
    let rest = String::from_utf8(client.rest().await).unwrap();
    assert!(!rest.contains("achievementUnlocked"), "{rest}");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(unlocked_events(&mut events).is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn an_unreadable_file_is_reported_once_a_run() {
    let rig = Rig::new();
    let id = rig
        .bed
        .seed(70, |game| game.achievement_sources = sources());
    rig.bed.put(FILE, "{ not json");
    let mut config = rig.config();
    config.achievement_poll = Duration::from_millis(20);
    let engine = LapisEngine::open(config).await.unwrap().0;
    let mut events = engine.subscribe();

    rig.launch(&engine, id).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    rig.exit(70);
    until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;
    tokio::time::sleep(Duration::from_millis(200)).await;

    let logged = engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    let found: Vec<_> = logged.iter().filter(|d| d.code == UNREADABLE).collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].game, Some(id));
    let path = Path::new(FILE).file_name().unwrap().to_string_lossy();
    assert!(
        found[0].message.contains(path.as_ref()),
        "{}",
        found[0].message
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn a_run_this_engine_did_not_start_is_read_at_its_end() {
    let bed = Bed::new();
    let id = bed.seed(70, |game| game.achievement_sources = sources());
    replace(
        &bed,
        FILE,
        r#"{"Z": {"earned": true, "earned_time": 1700000000}}"#,
    );
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();

    // As when an orphan adopted after a restart ends: no start was seen.
    engine.inner().publish(EngineEvent::GameExited {
        game_id: id,
        summary: ExitSummary::default(),
    });

    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::AchievementUnlocked { .. })
    })
    .await;
    let Some(EngineEvent::AchievementUnlocked {
        api_name,
        source,
        unlocked_at,
        ..
    }) = seen.last()
    else {
        panic!("{seen:?}");
    };
    assert_eq!(api_name, "Z");
    assert_eq!(source.as_deref(), Some("file:gse"));
    assert_eq!(*unlocked_at, at(1_700_000_000));
    engine.shutdown().await;
}
