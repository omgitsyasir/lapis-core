use std::collections::BTreeMap;

use chrono::{TimeDelta, Utc};
use lapis_domain::{GameState, Os};
use tokio::sync::broadcast::Receiver;

use super::*;
use crate::test_support::{Behavior, Fixture};
use crate::{LaunchEvent, liveness};

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn changes(pairs: &[(&str, Option<&str>)]) -> BTreeMap<String, Option<String>> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.map(str::to_owned)))
        .collect()
}

fn stored(f: &Fixture) -> Option<RunAttributesRecord> {
    f.store.setting(&run_attributes_key(f.game)).unwrap()
}

/// The attribute events waiting on `events`.
fn changed(events: &mut Receiver<LaunchEvent>) -> Vec<LaunchEvent> {
    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
        if matches!(event, LaunchEvent::RunAttributesChanged { .. }) {
            seen.push(event);
        }
    }
    seen
}

async fn launch_with(
    f: &Fixture,
    attributes: &[(&str, &str)],
) -> (GameLauncher, crate::LaunchHandle) {
    let launcher = f.launcher().await;
    let mut request = f.request();
    request.attributes = map(attributes);
    let handle = launcher.launch(request).await.unwrap();
    (launcher, handle)
}

#[tokio::test]
async fn a_launch_with_attributes_has_a_run_id_and_the_map() {
    let f = Fixture::new();
    let (launcher, handle) = launch_with(&f, &[("private", "true")]).await;

    let run = launcher.live_run(f.game).unwrap();
    assert_eq!(run.game_id, f.game);
    assert_eq!(run.attributes, map(&[("private", "true")]));
    assert_ne!(run.run_id, Uuid::nil());
    assert_eq!(launcher.live_runs().first(), Some(&run));
    let record = stored(&f).unwrap();
    assert_eq!(record.run_id, run.run_id);
    assert_eq!(record.attributes, run.attributes);

    f.runner.exit(0);
    handle.wait().await;
}

#[tokio::test]
async fn invalid_attributes_refuse_the_launch_before_the_game_is_claimed() {
    let f = Fixture::new();
    let launcher = f.launcher().await;
    let mut request = f.request();
    request.attributes = map(&[("Bad", "x")]);

    let failure = launcher.launch(request).await.unwrap_err();

    assert!(matches!(failure.error, LaunchError::InvalidAttributes(_)));
    assert_eq!(f.state(), GameState::Installed);
    assert!(f.store.list_open_sessions().unwrap().is_empty());
    assert!(f.runner.specs().is_empty());
    assert!(launcher.live_run(f.game).is_none());
    assert!(stored(&f).is_none());
}

#[tokio::test]
async fn a_set_adds_changes_and_removes_and_returns_the_whole_map() {
    let f = Fixture::new();
    let (launcher, handle) = launch_with(&f, &[("a", "1")]).await;
    let mut events = launcher.subscribe();

    let run = launcher
        .set_run_attributes(f.game, changes(&[("b", Some("2"))]))
        .await
        .unwrap();
    assert_eq!(run.attributes, map(&[("a", "1"), ("b", "2")]));
    let run = launcher
        .set_run_attributes(f.game, changes(&[("a", Some("9")), ("b", None)]))
        .await
        .unwrap();
    assert_eq!(run.attributes, map(&[("a", "9")]));

    assert_eq!(stored(&f).unwrap().attributes, run.attributes);
    let seen = changed(&mut events);
    assert_eq!(seen.len(), 2);
    let last = LaunchEvent::RunAttributesChanged {
        game_id: f.game,
        run_id: run.run_id,
        attributes: run.attributes,
    };
    assert_eq!(seen[1], last);

    f.runner.exit(0);
    handle.wait().await;
}

#[tokio::test]
async fn a_set_that_changes_nothing_writes_and_emits_nothing() {
    let f = Fixture::new();
    let (launcher, handle) = launch_with(&f, &[("a", "1")]).await;
    let mut events = launcher.subscribe();
    // A record the launcher would overwrite by any write.
    let mut marked = stored(&f).unwrap();
    marked
        .attributes
        .insert("marker".to_owned(), "m".to_owned());
    f.store
        .set_setting(&run_attributes_key(f.game), &marked)
        .unwrap();

    let run = launcher
        .set_run_attributes(f.game, changes(&[("a", Some("1")), ("zz", None)]))
        .await
        .unwrap();

    assert_eq!(run.attributes, map(&[("a", "1")]));
    assert!(changed(&mut events).is_empty());
    assert_eq!(stored(&f).unwrap().attributes, marked.attributes);

    f.runner.exit(0);
    handle.wait().await;
}

#[tokio::test]
async fn an_invalid_set_changes_nothing() {
    let f = Fixture::new();
    let (launcher, handle) = launch_with(&f, &[("a", "1")]).await;
    let mut events = launcher.subscribe();

    let bad = changes(&[("b", Some("2")), ("Bad", Some("x"))]);
    let error = launcher.set_run_attributes(f.game, bad).await.unwrap_err();

    assert!(matches!(error, LaunchError::InvalidAttributes(_)));
    let run = launcher.live_run(f.game).unwrap();
    assert_eq!(run.attributes, map(&[("a", "1")]));
    assert!(changed(&mut events).is_empty());

    f.runner.exit(0);
    handle.wait().await;
}

#[tokio::test]
async fn nothing_is_left_after_an_exit() {
    let f = Fixture::new();
    let (launcher, handle) = launch_with(&f, &[("a", "1")]).await;
    f.runner.exit(0);
    handle.wait().await;

    assert!(launcher.live_run(f.game).is_none());
    assert!(launcher.live_runs().is_empty());
    assert!(stored(&f).is_none());
    let late = launcher.set_run_attributes(f.game, changes(&[])).await;
    assert!(matches!(late, Err(LaunchError::NotRunning(id)) if id == f.game));
}

#[tokio::test]
async fn nothing_is_left_after_a_failed_start() {
    let f = Fixture::new();
    f.runner.set("game.exe", Behavior::SpawnError);
    let launcher = f.launcher().await;
    let mut request = f.request();
    request.attributes = map(&[("a", "1")]);

    assert!(launcher.launch(request).await.is_err());

    assert!(launcher.live_run(f.game).is_none());
    assert!(stored(&f).is_none());
    assert_eq!(f.state(), GameState::Installed);
}

/// What an engine that stopped mid-run leaves behind, the game being this test process.
fn orphaned(f: &Fixture) {
    f.store.claim_running(f.game).unwrap();
    let pid = std::process::id();
    let started = Utc::now() - TimeDelta::seconds(90);
    let session = f.store.start_session(f.game, "pc", started).unwrap();
    f.store
        .set_session_process(session.id, pid, liveness::start_mark(pid))
        .unwrap();
}

#[tokio::test]
async fn nothing_is_left_after_a_forget() {
    let f = Fixture::new();
    orphaned(&f);
    let record = RunAttributesRecord {
        run_id: Uuid::new_v4(),
        attributes: map(&[("a", "1")]),
    };
    f.store
        .set_setting(&run_attributes_key(f.game), &record)
        .unwrap();
    let (launcher, _) = f.open_on(Os::Windows).await;
    assert!(launcher.live_run(f.game).is_some());

    launcher.forget_run(f.game).await.unwrap();

    assert!(launcher.live_run(f.game).is_none());
    assert!(stored(&f).is_none());
}

#[tokio::test]
async fn an_adopted_run_keeps_its_run_id_and_attributes() {
    let f = Fixture::new();
    orphaned(&f);
    let record = RunAttributesRecord {
        run_id: Uuid::new_v4(),
        attributes: map(&[("private", "true")]),
    };
    f.store
        .set_setting(&run_attributes_key(f.game), &record)
        .unwrap();

    let (launcher, report) = f.open_on(Os::Windows).await;

    assert_eq!(report.still_running, [f.game]);
    let run = launcher.live_run(f.game).unwrap();
    assert_eq!(run.run_id, record.run_id);
    assert_eq!(run.attributes, record.attributes);
}

#[tokio::test]
async fn an_adopted_run_without_a_record_gets_a_fresh_run_id() {
    let f = Fixture::new();
    orphaned(&f);

    let (launcher, _) = f.open_on(Os::Windows).await;

    let run = launcher.live_run(f.game).unwrap();
    assert!(run.attributes.is_empty());
    assert_eq!(stored(&f).unwrap().run_id, run.run_id);
}

#[tokio::test]
async fn the_record_of_a_run_that_is_over_is_dropped_at_open() {
    let f = Fixture::new();
    let record = RunAttributesRecord {
        run_id: Uuid::new_v4(),
        attributes: map(&[("a", "1")]),
    };
    f.store
        .set_setting(&run_attributes_key(f.game), &record)
        .unwrap();

    let (launcher, _) = f.open_on(Os::Windows).await;

    assert!(launcher.live_run(f.game).is_none());
    assert!(stored(&f).is_none());
}

#[tokio::test]
async fn two_concurrent_sets_leave_the_stored_record_equal_to_the_last_event() {
    let f = Fixture::new();
    let (launcher, handle) = launch_with(&f, &[]).await;
    let mut events = launcher.subscribe();

    let (one, two) = tokio::join!(
        launcher.set_run_attributes(f.game, changes(&[("k", Some("one"))])),
        launcher.set_run_attributes(f.game, changes(&[("k", Some("two"))])),
    );
    one.unwrap();
    two.unwrap();

    let seen = changed(&mut events);
    let Some(LaunchEvent::RunAttributesChanged { attributes, .. }) = seen.last() else {
        panic!("no event");
    };
    assert_eq!(&stored(&f).unwrap().attributes, attributes);
    assert_eq!(&launcher.live_run(f.game).unwrap().attributes, attributes);

    f.runner.exit(0);
    handle.wait().await;
}
