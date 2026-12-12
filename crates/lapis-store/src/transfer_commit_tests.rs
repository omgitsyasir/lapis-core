use lapis_domain::{GameEntity, GameSourceKind, GameVersion, LaunchAction, TransferKind};

use super::*;
use crate::Enqueued;
use crate::test_support::{at, game};

fn install() -> InstallCommit {
    InstallCommit {
        install_dir: "/games/a".into(),
        install_size_bytes: 9,
        tree_hash: TreeHash::from_hex(&"a".repeat(64)).unwrap(),
        protection: ProtectionInfo {
            drm: vec!["SteamStub".into()],
            ..Default::default()
        },
        delivered: DeliveredContent {
            actions: vec![LaunchAction::primary("Play", "game.exe")],
            ..Default::default()
        },
    }
}

#[test]
fn commit_install_updates_game_and_job_together() {
    let store = Store::open_in_memory().unwrap();
    let job = TransferJob::new(TransferKind::Depot, GameSourceKind::Depot, "Game", at(1));
    let Enqueued::Created(mut job) = store.enqueue_transfer(&game(70), job).unwrap() else {
        panic!("not created");
    };
    let game_id = job.game_id.unwrap();
    job.transition_to(TransferState::Running, at(2)).unwrap();
    store.save_transfer(&job).unwrap();
    store
        .set_game_state(game_id, GameState::Transferring, None)
        .unwrap();
    let snapshot = || {
        (
            store.game(game_id).unwrap(),
            store.transfer(job.id).unwrap(),
        )
    };
    let before = snapshot();

    let mut done = job.clone();
    done.transition_to(TransferState::Completed, at(3)).unwrap();
    // The job write comes after the game write, so failing it tests the rollback.
    store
        .lock()
        .execute_batch(
            "CREATE TRIGGER refuse BEFORE UPDATE ON transfer_jobs
             BEGIN SELECT RAISE(ABORT, 'refused'); END",
        )
        .unwrap();
    assert!(store.commit_install(&done, &install()).is_err());
    assert_eq!(snapshot(), before);
    store.lock().execute_batch("DROP TRIGGER refuse").unwrap();

    let state = store.commit_install(&done, &install()).unwrap();
    assert_eq!(state, GameState::Installed);
    let record = store.game(game_id).unwrap().unwrap();
    assert_eq!(record.install_size_bytes, Some(9));
    let mut delivered = install().delivered.actions;
    delivered[0].id = "play".into();
    assert_eq!(record.actions, delivered);
    assert_eq!(record.metadata.protection.drm, ["SteamStub"]);
    assert_eq!(store.transfer(job.id).unwrap(), Some(done.clone()));
    assert!(store.commit_install(&done, &install()).is_err());
}

fn version(build: &str) -> GameVersion {
    GameVersion {
        build_id: Some(build.into()),
        ..Default::default()
    }
}

/// The record after `install` commits onto one that had `before`.
fn committed(before: &GameEntity, install: &InstallCommit) -> GameEntity {
    let store = Store::open_in_memory().unwrap();
    let job = TransferJob::new(TransferKind::Depot, GameSourceKind::Depot, "Game", at(1));
    let Enqueued::Created(mut job) = store.enqueue_transfer(before, job).unwrap() else {
        panic!("not created");
    };
    let id = job.game_id.unwrap();
    store
        .edit_game(id, |game| {
            game.tree_hash.clone_from(&before.tree_hash);
            game.version.clone_from(&before.version);
            game.available_version.clone_from(&before.available_version);
            Ok(())
        })
        .unwrap();
    job.transition_to(TransferState::Running, at(2)).unwrap();
    store.save_transfer(&job).unwrap();
    store
        .set_game_state(id, GameState::Transferring, None)
        .unwrap();
    job.transition_to(TransferState::Completed, at(3)).unwrap();
    store.commit_install(&job, install).unwrap();
    store.game(id).unwrap().unwrap()
}

#[test]
fn a_commit_keeps_the_version_only_while_it_is_true() {
    let mut before = game(70);
    before.tree_hash = Some(install().tree_hash.to_string());
    before.version = Some(version("1"));
    before.available_version = Some(version("2"));

    let same = committed(&before, &install());
    assert_eq!(same.version, Some(version("1")));
    assert_eq!(same.available_version, Some(version("2")));

    let mut changed = install();
    changed.tree_hash = TreeHash::from_hex(&"b".repeat(64)).unwrap();
    let unknown = committed(&before, &changed);
    assert_eq!(unknown.version, None);
    assert_eq!(unknown.available_version, Some(version("2")));

    changed.delivered.version = Some(version("2"));
    let updated = committed(&before, &changed);
    assert_eq!(updated.version, Some(version("2")));
    assert_eq!(updated.available_version, None);
}
