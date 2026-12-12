use std::fs;
use std::path::Path;

use lapis_domain::{
    GameSource, GameSourceKind, GameVersion, InstallOrigin, LaunchAction, PendingCommit,
    TransferKind, TransferState, TreeHash,
};

use super::*;
use crate::test_support::{at, game};
use crate::{Enqueued, GameSettle};

fn adopted(app_id: u64, dir: &str) -> GameEntity {
    let mut entity = game(app_id);
    entity.install_dir = Some(dir.into());
    entity.install_origin = InstallOrigin::Adopted;
    entity.state = GameState::Installed;
    entity.actions = vec![LaunchAction::primary("Play", "game.exe")];
    entity.sources = vec![GameSource::new(GameSourceKind::Local, "manual", dir)];
    entity
}

fn job(destination: &str) -> TransferJob {
    let mut job = TransferJob::new(TransferKind::Depot, GameSourceKind::Depot, "Game", at(1));
    job.destination = Some(destination.to_owned());
    job
}

#[test]
fn an_edit_keeps_ids_and_playtime_and_a_failed_one_writes_nothing() {
    let store = Store::open_in_memory().unwrap();
    let mut entity = game(70);
    entity.playtime.record_session("pc", at(1), 60);
    let id = store.upsert_game(&entity).unwrap();
    let before = store.game(id).unwrap().unwrap();

    let (value, after) = store
        .edit_game(id, |game| {
            game.id = Uuid::new_v4();
            game.canonical_id = lapis_domain::CanonicalId::steam(71);
            game.title = "Renamed".into();
            game.playtime = Default::default();
            Ok(7)
        })
        .unwrap();
    assert_eq!(value, 7);
    assert_eq!((after.id, &after.canonical_id), (id, &before.canonical_id));
    let stored = store.game(id).unwrap().unwrap();
    assert_eq!(stored.title, "Renamed");
    assert_eq!(stored.playtime, before.playtime);
    assert_eq!(store.games().unwrap().len(), 1);

    let refused = store.edit_game(id, |game| {
        game.title = "Lost".into();
        Err::<(), _>(StoreError::AlreadyRunning(id))
    });
    assert!(refused.is_err());
    assert_eq!(store.game(id).unwrap().unwrap().title, "Renamed");
    assert!(matches!(
        store.edit_game(Uuid::new_v4(), |_| Ok(())),
        Err(StoreError::NotFound { entity: "game", .. })
    ));
}

#[test]
fn an_edit_returns_actions_with_ids() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(70)).unwrap();

    let ((), after) = store
        .edit_game(id, |game| {
            game.actions = vec![LaunchAction::primary("Play", "a.exe"); 2];
            Ok(())
        })
        .unwrap();

    let ids: Vec<&str> = after.actions.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["play", "play-2"]);
    assert_eq!(store.game(id).unwrap(), Some(after));
}

#[test]
fn adopting_binds_only_a_record_with_no_install() {
    let store = Store::open_in_memory().unwrap();
    let mut known = game(70);
    known.title = "Known".into();
    known.metadata.protection.drm = vec!["SteamStub".into()];
    known.playtime.record_session("pc", at(1), 60);
    let id = store.upsert_game(&known).unwrap();

    let mut new = adopted(70, "/games/a");
    new.metadata.description = Some("Text".into());
    assert_eq!(store.adopt_game(&new).unwrap(), id);
    let record = store.game(id).unwrap().unwrap();
    assert_eq!(record.title, "Known");
    assert_eq!(record.state, GameState::Installed);
    assert_eq!(record.install_origin, InstallOrigin::Adopted);
    assert_eq!(record.metadata.description.as_deref(), Some("Text"));
    assert_eq!(record.metadata.protection.drm, ["SteamStub"]);
    assert_eq!(record.sources, new.sources);
    assert_eq!(record.playtime.total_seconds(), 60);

    assert!(matches!(
        store.adopt_game(&adopted(70, "/games/b")),
        Err(StoreError::GameExists(found)) if found == id
    ));
    for dir in ["/games/A", "/games/a/inside", "/games"] {
        assert!(matches!(
            store.adopt_game(&adopted(71, dir)),
            Err(StoreError::InstallDirTaken(_))
        ));
    }
    assert_eq!(store.games().unwrap().len(), 1);
}

#[test]
fn adopting_forgets_the_installed_build_but_not_the_offered_one() {
    let store = Store::open_in_memory().unwrap();
    let version = |build: &str| GameVersion {
        build_id: Some(build.into()),
        ..Default::default()
    };
    let mut known = game(70);
    known.version = Some(version("1"));
    known.available_version = Some(version("2"));
    let id = store.upsert_game(&known).unwrap();

    assert_eq!(store.adopt_game(&adopted(70, "/games/a")).unwrap(), id);

    let record = store.game(id).unwrap().unwrap();
    assert_eq!(record.version, None);
    assert_eq!(record.available_version, Some(version("2")));
}

#[test]
fn adopting_respects_active_transfers() {
    let store = Store::open_in_memory().unwrap();
    store
        .enqueue_transfer(&game(70), job("/games/queued"))
        .unwrap();

    assert!(matches!(
        store.adopt_game(&adopted(70, "/games/mine")),
        Err(StoreError::GameExists(_))
    ));
    assert!(matches!(
        store.adopt_game(&adopted(71, "/games/queued/inside")),
        Err(StoreError::InstallDirTaken(_))
    ));
}

#[test]
fn a_transfer_never_goes_over_an_adopted_install() {
    let store = Store::open_in_memory().unwrap();
    let id = store.adopt_game(&adopted(70, "/games/a")).unwrap();
    let before = store.game(id).unwrap();

    for destination in ["/games/a", "/games/elsewhere"] {
        assert!(matches!(
            store.enqueue_transfer(&game(70), job(destination)),
            Err(StoreError::InstallAdopted(_))
        ));
    }
    assert_eq!(store.game(id).unwrap(), before);
    assert!(store.transfers(None, 10).unwrap().is_empty());

    store
        .set_game_state(id, GameState::Broken, Some("gone"))
        .unwrap();
    assert!(matches!(
        store.enqueue_transfer(&game(70), job("/games/a")),
        Err(StoreError::InstallAdopted(_))
    ));
}

/// A store with a failed fresh install of app 80 into `/games/80`.
fn stopped_job(half_applied: bool) -> (Store, Uuid) {
    let store = Store::open_in_memory().unwrap();
    let Enqueued::Created(mut job) = store.enqueue_transfer(&game(80), job("/games/80")).unwrap()
    else {
        panic!("not queued");
    };
    job.transition_to(TransferState::Running, at(2)).unwrap();
    job.pending_commit = half_applied.then(|| PendingCommit {
        tree_hash: TreeHash::from_hex(&"0".repeat(64)).unwrap(),
        install_size_bytes: 2,
        protection: Default::default(),
        replaces_existing: false,
    });
    store.save_transfer(&job).unwrap();
    job.transition_to(TransferState::Failed, at(3)).unwrap();
    let settle = GameSettle {
        state: if half_applied {
            GameState::Broken
        } else {
            GameState::Catalog
        },
        detail: None,
        clear_overlay: false,
    };
    store.settle_transfer(&job, Some(&settle)).unwrap();
    let id = job.game_id.unwrap();
    (store, id)
}

#[test]
fn a_half_applied_transfer_keeps_its_destination() {
    let (store, id) = stopped_job(true);
    let before = store.games().unwrap();

    for dir in ["/games/80", "/games/elsewhere"] {
        assert!(matches!(
            store.adopt_game(&adopted(80, dir)),
            Err(StoreError::GameExists(found)) if found == id
        ));
    }
    for dir in ["/games/80", "/games/80/inside", "/games"] {
        assert!(matches!(
            store.adopt_game(&adopted(81, dir)),
            Err(StoreError::InstallDirTaken(_))
        ));
    }
    assert_eq!(store.games().unwrap(), before);
}

#[test]
fn a_stopped_transfer_with_nothing_half_applied_blocks_nothing() {
    let (store, id) = stopped_job(false);
    assert_eq!(store.adopt_game(&adopted(80, "/games/80")).unwrap(), id);

    let (store, _) = stopped_job(false);
    store.adopt_game(&adopted(81, "/games/80")).unwrap();
}

/// A directory link, or a junction on Windows, which needs no privilege.
fn link_dir(to: &Path, at: &Path) -> bool {
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(to, at).is_ok();
    #[cfg(windows)]
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .args([at, to])
        .output()
        .is_ok_and(|out| out.status.success());
    made
}

#[test]
fn a_folder_cannot_be_claimed_again_through_a_linked_parent() {
    let temp = tempfile::tempdir().unwrap();
    let real = temp.path().join("real");
    let linked = temp.path().join("linked");
    fs::create_dir_all(real.join("a")).unwrap();
    if !link_dir(&real, &linked) {
        return;
    }
    let text = |path: std::path::PathBuf| path.to_string_lossy().into_owned();

    for (first, second) in [(&real, &linked), (&linked, &real)] {
        let store = Store::open_in_memory().unwrap();
        store
            .adopt_game(&adopted(70, &text(first.join("a"))))
            .unwrap();
        assert!(matches!(
            store.adopt_game(&adopted(71, &text(second.join("a")))),
            Err(StoreError::InstallDirTaken(_))
        ));
    }

    // A destination that does not exist yet is resolved through its parent.
    let store = Store::open_in_memory().unwrap();
    store
        .enqueue_transfer(&game(70), job(&text(linked.join("new"))))
        .unwrap();
    assert!(matches!(
        store.adopt_game(&adopted(71, &text(real.join("new")))),
        Err(StoreError::InstallDirTaken(_))
    ));
}

#[test]
fn a_transfer_cannot_be_led_into_an_imported_folder_by_a_link() {
    let temp = tempfile::tempdir().unwrap();
    let imported = temp.path().join("imported");
    let linked = temp.path().join("linked");
    fs::create_dir_all(&imported).unwrap();
    if !link_dir(&imported, &linked) {
        return;
    }
    let text = |path: std::path::PathBuf| path.to_string_lossy().into_owned();
    let inside = text(linked.join("newsub"));
    let taken = |error| matches!(error, StoreError::DestinationTaken(_));

    let store = Store::open_in_memory().unwrap();
    let queued = store.enqueue_transfer(&game(70), job(&inside)).unwrap();
    let crate::Enqueued::Created(mut stopped) = queued else {
        panic!("already active");
    };
    stopped
        .transition_to(lapis_domain::TransferState::Cancelled, at(3))
        .unwrap();
    store.save_transfer(&stopped).unwrap();
    store
        .adopt_game(&adopted(71, &text(imported.clone())))
        .unwrap();

    assert!(taken(store.resume_transfer(stopped.id, at(4)).unwrap_err()));
    let refused = store.enqueue_transfer(&game(72), job(&inside));
    assert!(taken(refused.unwrap_err()));
    assert_eq!(store.games().unwrap().len(), 2);
}
