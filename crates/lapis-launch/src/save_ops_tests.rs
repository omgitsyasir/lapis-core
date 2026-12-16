use lapis_domain::{ActionKind, CanonicalId, GameState, LaunchAction, Os, PrefixTarget, Runtime};
use lapis_saves::{NodeTarget, SavesError};

use crate::test_support::Fixture;
use crate::{Compat, FastForward, LaunchError};

#[tokio::test]
async fn a_restore_brings_back_an_earlier_save() {
    let f = Fixture::new();
    let launcher = f.launcher().await;
    let first = launcher.snapshot_saves(f.request()).await.unwrap();
    let id = first.fingerprint.unwrap();
    assert_eq!(f.state(), GameState::Installed);
    f.put("game/save/slot", "after");

    let report = launcher.restore_saves(f.request(), &id).await.unwrap();

    assert_eq!(f.read("game/save/slot"), "before");
    assert!(report.preserved.is_some());
    assert_eq!(f.state(), GameState::Installed);
    assert!(f.runner.specs().is_empty());
}

#[tokio::test]
async fn saves_are_left_alone_while_the_game_runs() {
    let f = Fixture::new();
    let launcher = f.launcher().await;
    let handle = launcher.launch(f.request()).await.unwrap();

    let snapshot = launcher.snapshot_saves(f.request()).await;
    let restore = launcher.restore_saves(f.request(), "any").await;

    assert!(matches!(snapshot, Err(LaunchError::AlreadyRunning(_))));
    assert!(matches!(restore, Err(LaunchError::AlreadyRunning(_))));
    assert_eq!(f.state(), GameState::Running);
    f.runner.exit(0);
    handle.wait().await;
}

#[tokio::test]
async fn a_failed_save_operation_releases_the_game() {
    let f = Fixture::new();
    let launcher = f.launcher().await;

    let restore = launcher.restore_saves(f.request(), "missing").await;
    assert!(matches!(restore, Err(LaunchError::Saves(_))), "{restore:?}");
    assert_eq!(f.state(), GameState::Installed);

    // Unlike a first launch, there is nothing to do without the prefix.
    f.edit(|g| g.actions[0].runtime = Runtime::Wine);
    let mut request = f.request();
    request.compat = Some(Compat {
        program: "wine".to_owned(),
        args: Vec::new(),
        env: Default::default(),
        prefix: PrefixTarget::new(f.path("prefix"), "me"),
    });
    let (linux, _) = f.open_on(Os::Linux).await;
    let snapshot = linux.snapshot_saves(request).await;
    assert!(
        matches!(
            snapshot,
            Err(LaunchError::Saves(SavesError::PrefixNotFound(_)))
        ),
        "{snapshot:?}"
    );
    assert_eq!(f.state(), GameState::Installed);
}

#[tokio::test]
async fn saves_are_backed_up_and_restored_when_nothing_may_be_launched() {
    let locked = |a: &mut LaunchAction| a.requires_dlc = Some(CanonicalId::steam(71));
    let other_branch = |a: &mut LaunchAction| a.branch = Some("beta".to_owned());
    let tool = |a: &mut LaunchAction| a.kind = ActionKind::Tool;
    let missing = |a: &mut LaunchAction| a.executable = "gone.exe".to_owned();
    for gate in [locked, other_branch, tool, missing] {
        let f = Fixture::new();
        f.edit(|g| gate(&mut g.actions[0]));
        let launcher = f.launcher().await;
        assert!(launcher.launch(f.request()).await.is_err());

        let taken = launcher.snapshot_saves(f.request()).await.unwrap();
        f.put("game/save/slot", "after");
        let id = taken.fingerprint.unwrap();
        launcher.restore_saves(f.request(), &id).await.unwrap();

        assert_eq!(f.read("game/save/slot"), "before");
    }
}

#[tokio::test]
async fn a_save_operation_still_needs_a_known_action_and_a_compat_tool() {
    let f = Fixture::new();
    f.edit(|g| {
        g.actions[0].runtime = Runtime::Proton;
        g.actions[0].requires_dlc = Some(CanonicalId::steam(71));
    });
    let (linux, _) = f.open_on(Os::Linux).await;
    let mut request = f.request();

    let snapshot = linux.snapshot_saves(request.clone()).await;
    assert!(
        matches!(snapshot, Err(LaunchError::RunnerRequired)),
        "{snapshot:?}"
    );
    request.action = Some("other".to_owned());
    let snapshot = linux.snapshot_saves(request).await;
    assert!(
        matches!(snapshot, Err(LaunchError::UnknownAction(_))),
        "{snapshot:?}"
    );
}

#[tokio::test]
async fn a_game_that_is_not_installed_is_refused() {
    let f = Fixture::new();
    f.edit(|g| g.state = GameState::Broken);
    let launcher = f.launcher().await;

    let snapshot = launcher.snapshot_saves(f.request()).await;

    assert!(
        matches!(snapshot, Err(LaunchError::NotInstalled(_))),
        "{snapshot:?}"
    );
    assert_eq!(f.state(), GameState::Broken);
}

/// The newest node of the fixture's game that holds `manifest`'s state, as (node, manifest).
fn nodes(f: &Fixture) -> Vec<(String, String)> {
    let game = f.entity().id;
    let rows = f.store.save_nodes(game).unwrap();
    rows.into_iter().map(|n| (n.node, n.manifest)).collect()
}

#[tokio::test]
async fn a_fast_forward_restores_a_node_when_the_saves_match_the_head() {
    let f = Fixture::new();
    let launcher = f.synced_launcher().await;
    launcher.snapshot_saves(f.request()).await.unwrap();
    let (first, manifest) = nodes(&f).remove(0);
    f.put("game/save/slot", "later");
    launcher.snapshot_saves(f.request()).await.unwrap();
    assert_eq!(nodes(&f).len(), 2);

    let done = launcher
        .fast_forward(f.request(), first.clone(), manifest)
        .await
        .unwrap();

    assert_eq!(done, FastForward::Restored);
    assert_eq!(f.read("game/save/slot"), "before");
    // The head moved to the node; no node was added.
    assert_eq!(nodes(&f).len(), 2);
    let heads = f.store.save_nodes(f.entity().id).unwrap();
    assert!(
        heads
            .iter()
            .any(|n| n.node == first && !n.head_of.is_empty())
    );
    assert_eq!(f.state(), GameState::Installed);
}

#[tokio::test]
async fn a_fast_forward_over_changed_saves_records_them_and_restores_nothing() {
    let f = Fixture::new();
    let launcher = f.synced_launcher().await;
    launcher.snapshot_saves(f.request()).await.unwrap();
    let (first, manifest) = nodes(&f).remove(0);
    f.put("game/save/slot", "unsaved");

    let done = launcher
        .fast_forward(f.request(), first, manifest)
        .await
        .unwrap();

    assert!(
        matches!(done, FastForward::Diverged { save_id: Some(_) }),
        "{done:?}"
    );
    assert_eq!(f.read("game/save/slot"), "unsaved");
    assert_eq!(nodes(&f).len(), 2);
}

#[tokio::test]
async fn a_fast_forward_needs_the_game_installed_and_idle() {
    let f = Fixture::new();
    let launcher = f.synced_launcher().await;
    launcher.snapshot_saves(f.request()).await.unwrap();
    let (node, manifest) = nodes(&f).remove(0);

    let handle = launcher.launch(f.request()).await.unwrap();
    let busy = launcher
        .fast_forward(f.request(), node.clone(), manifest.clone())
        .await;
    assert!(
        matches!(busy, Err(LaunchError::AlreadyRunning(_))),
        "{busy:?}"
    );
    f.runner.exit(0);
    handle.wait().await;

    f.edit(|g| g.state = GameState::Broken);
    let away = launcher.fast_forward(f.request(), node, manifest).await;
    assert_eq!(away.unwrap(), FastForward::NotHere);
}

#[tokio::test]
async fn a_node_restore_and_a_kept_merge_go_through_the_launcher() {
    let f = Fixture::new();
    let launcher = f.synced_launcher().await;
    launcher.snapshot_saves(f.request()).await.unwrap();
    let (node, manifest) = nodes(&f).remove(0);
    f.put("game/save/slot", "later");
    launcher.snapshot_saves(f.request()).await.unwrap();
    let heads = nodes(&f);
    let parents: Vec<String> = heads.iter().map(|(n, _)| n.clone()).collect();
    let target = NodeTarget::Merge {
        parents,
        manifest: manifest.clone(),
        labels: Vec::new(),
    };

    let save_id = launcher
        .snapshot_saves(f.request())
        .await
        .unwrap()
        .fingerprint
        .unwrap();
    launcher
        .restore_node(f.request(), save_id, target.clone())
        .await
        .unwrap();
    assert_eq!(f.read("game/save/slot"), "later");
    assert!(nodes(&f).iter().any(|(n, _)| *n != node));

    let kept = launcher
        .record_merge(f.request(), target, chrono::Utc::now())
        .await;
    assert!(kept.is_ok(), "{kept:?}");
    assert_eq!(f.read("game/save/slot"), "later");
}
