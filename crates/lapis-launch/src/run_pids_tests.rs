use std::io;

use super::*;
use crate::test_support::{Behavior, Fixture, wait_until};

#[tokio::test]
async fn the_scripted_tree_is_returned_and_the_game_is_live() {
    let f = Fixture::new();
    let launcher = f.launcher().await;
    assert!(launcher.live_games().is_empty());

    let handle = launcher.launch(f.request()).await.unwrap();
    let root = std::process::id();
    f.runner.set_tree(Ok(vec![root, 11, 12]));

    assert_eq!(launcher.run_pids(f.game).await.unwrap(), [root, 11, 12]);
    assert_eq!(launcher.live_games(), [f.game]);
    f.runner.set_tree(Ok(vec![root, 12]));
    assert_eq!(launcher.run_pids(f.game).await.unwrap(), [root, 12]);

    f.runner.exit(0);
    handle.wait().await;
}

#[tokio::test]
async fn a_runner_that_cannot_list_a_tree_gives_the_root() {
    let f = Fixture::new();
    let launcher = f.launcher().await;
    let handle = launcher.launch(f.request()).await.unwrap();

    // The fake runner answers Unsupported until a tree is scripted.
    assert_eq!(
        launcher.run_pids(f.game).await.unwrap(),
        [std::process::id()]
    );

    f.runner.exit(0);
    handle.wait().await;
}

#[tokio::test]
async fn a_root_that_is_gone_gives_nothing() {
    let f = Fixture::new();
    let launcher = f.launcher().await;
    let handle = launcher.launch(f.request()).await.unwrap();
    f.runner.set_tree(Err(io::ErrorKind::NotFound));

    assert_eq!(launcher.run_pids(f.game).await.unwrap(), Vec::<u32>::new());

    f.runner.exit(0);
    handle.wait().await;
}

#[tokio::test]
async fn an_unknown_game_is_not_running() {
    let f = Fixture::new();
    let launcher = f.launcher().await;

    let result = launcher.run_pids(f.game).await;

    assert!(
        matches!(result, Err(LaunchError::NotRunning(id)) if id == f.game),
        "{result:?}"
    );
}

#[tokio::test]
async fn a_run_still_starting_has_no_pids_and_is_not_yet_live() {
    let f = Fixture::new();
    f.edit(|g| g.scripts.pre_launch = f.hook("pre"));
    f.runner.set("pre", Behavior::Hang);
    let launcher = f.launcher().await;
    let (starting, request) = (launcher.clone(), f.request());
    let launch = tokio::spawn(async move { starting.launch(request).await });
    wait_until(|| !f.runner.specs().is_empty()).await;
    f.runner.set_tree(Ok(vec![1, 2]));

    assert_eq!(launcher.run_pids(f.game).await.unwrap(), Vec::<u32>::new());
    assert!(launcher.live_games().is_empty());

    launch.abort();
}
