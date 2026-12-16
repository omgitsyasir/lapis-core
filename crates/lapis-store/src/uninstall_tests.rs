use lapis_domain::{GameSourceKind, PendingCommit, TransferJob, TransferKind, TransferState};

use super::*;
use crate::test_support::{at, game};

fn stored(store: &Store, state: GameState) -> Uuid {
    let mut entity = game(70);
    entity.state = state;
    store.upsert_game(&entity).unwrap()
}

fn job(store: &Store, game: Uuid, state: TransferState) -> TransferJob {
    let mut job = TransferJob::new(TransferKind::Depot, GameSourceKind::Depot, "Game", at(1));
    job.game_id = Some(game);
    job.state = state;
    job.destination = Some("/games/a".to_owned());
    store.save_transfer(&job).unwrap();
    job
}

fn claim(store: &Store, id: Uuid) -> Result<GameEntity> {
    store.claim_uninstall(id, &"journal")
}

#[test]
fn a_claim_is_refused_in_every_busy_state() {
    for state in GameState::ALL {
        let store = Store::open_in_memory().unwrap();
        let id = stored(&store, state);
        let claimed = claim(&store, id);
        match state {
            GameState::Running | GameState::Suspended => {
                assert!(matches!(claimed, Err(StoreError::AlreadyRunning(_))));
            }
            GameState::Queued | GameState::Transferring => {
                assert!(matches!(claimed, Err(StoreError::TransferActive(_))));
            }
            _ => {
                claimed.unwrap();
                assert!(matches!(claim(&store, id), Err(StoreError::Busy(_))));
                assert!(matches!(
                    store.uninstall_ready(id),
                    Err(StoreError::Busy(_))
                ));
            }
        }
    }
    let store = Store::open_in_memory().unwrap();
    assert!(matches!(
        claim(&store, Uuid::new_v4()),
        Err(StoreError::NotFound { .. })
    ));
}

#[test]
fn a_live_session_an_active_job_and_a_half_applied_one_refuse_a_claim() {
    let store = Store::open_in_memory().unwrap();
    let id = stored(&store, GameState::Broken);
    let session = store.start_session(id, "pc", at(1)).unwrap();
    assert!(matches!(
        claim(&store, id),
        Err(StoreError::AlreadyRunning(_))
    ));
    store.abandon_session(session.id).unwrap();

    for state in [
        TransferState::Queued,
        TransferState::Running,
        TransferState::Paused,
    ] {
        let mut active = job(&store, id, state);
        assert!(
            matches!(claim(&store, id), Err(StoreError::TransferActive(j)) if j == active.id),
            "{state:?}"
        );
        store.delete_transfer(active.id).unwrap();
        active.state = TransferState::Interrupted;
        active.pending_commit = Some(PendingCommit {
            tree_hash: lapis_domain::TreeHash::from_hex(&"0".repeat(64)).unwrap(),
            install_size_bytes: 0,
            protection: Default::default(),
            replaces_existing: false,
        });
        store.save_transfer(&active).unwrap();
        assert!(matches!(
            claim(&store, id),
            Err(StoreError::HalfApplied(j)) if j == active.id
        ));
        store.delete_transfer(active.id).unwrap();
    }
    claim(&store, id).unwrap();
}

#[test]
fn nothing_else_touches_a_claimed_game() {
    let store = Store::open_in_memory().unwrap();
    let id = stored(&store, GameState::Installed);
    let mut old = job(&store, id, TransferState::Interrupted);
    old.record_created = true;
    store.save_transfer(&old).unwrap();
    claim(&store, id).unwrap();
    let before = store.game(id).unwrap().unwrap();
    let busy = |error: StoreError| matches!(error, StoreError::Busy(game) if game == id);

    assert!(busy(store.claim_running(id).unwrap_err()));
    let mut queued = TransferJob::new(TransferKind::Depot, GameSourceKind::Depot, "Game", at(2));
    queued.destination = Some("/games/b".to_owned());
    assert!(busy(store.enqueue_transfer(&game(70), queued).unwrap_err()));
    assert!(busy(store.resume_transfer(old.id, at(3)).unwrap_err()));
    let mut adopted = game(70);
    adopted.install_dir = Some("/games/c".into());
    assert!(busy(store.adopt_game(&adopted).unwrap_err()));
    let edited = store.edit_game(id, |g| {
        g.title = "Other".to_owned();
        Ok(())
    });
    assert!(busy(edited.unwrap_err()));
    assert!(busy(
        store
            .set_config_profiles(id, &[], &Default::default())
            .unwrap_err()
    ));
    let unknown = store.set_config_profiles(Uuid::new_v4(), &[], &Default::default());
    assert!(matches!(unknown, Err(StoreError::NotFound { .. })));
    assert_eq!(store.game(id).unwrap().unwrap(), before);
    assert_eq!(store.transfers(None, 10).unwrap(), [old.clone()]);

    store.discard_transfer(old.id).unwrap();
    assert!(store.game(id).unwrap().is_some());
}

#[test]
fn finishing_keeps_the_record_or_removes_it() {
    let store = Store::open_in_memory().unwrap();
    let id = stored(&store, GameState::Installed);
    let mut old = job(&store, id, TransferState::Interrupted);
    old.record_created = true;
    store.save_transfer(&old).unwrap();
    let gone = lapis_domain::host_language_key();
    let stays = lapis_domain::device_id_key();
    store.set_setting(&gone, &"en".to_owned()).unwrap();
    store.set_setting(&stays, &"d".to_owned()).unwrap();
    claim(&store, id).unwrap();

    let finish = UninstallFinish {
        settings: vec![gone.into_name()],
        ..Default::default()
    };
    store
        .finish_uninstall(id, &finish, |g| g.title = "Edited".to_owned())
        .unwrap();

    assert_eq!(store.game(id).unwrap().unwrap().title, "Edited");
    assert_eq!(store.all_setting_keys().unwrap(), [stays.as_str()]);
    assert!(store.uninstalls::<String>().unwrap().is_empty());
    assert!(!store.transfer(old.id).unwrap().unwrap().record_created);
    store.discard_transfer(old.id).unwrap();
    assert!(store.game(id).unwrap().is_some());

    claim(&store, id).unwrap();
    let remove = UninstallFinish {
        remove_record: true,
        ..Default::default()
    };
    store.finish_uninstall(id, &remove, |_| {}).unwrap();
    assert!(store.game(id).unwrap().is_none());
    assert!(store.uninstalls::<String>().unwrap().is_empty());
}

#[test]
fn giving_up_releases_and_may_mark_the_game_broken() {
    let store = Store::open_in_memory().unwrap();
    let id = stored(&store, GameState::Installed);
    claim(&store, id).unwrap();
    store.save_uninstall(id, &"later").unwrap();
    assert_eq!(
        store.uninstalls::<String>().unwrap(),
        [(id, "later".to_owned())]
    );

    store.fail_uninstall(id, Some("half gone")).unwrap();

    let game = store.game(id).unwrap().unwrap();
    assert_eq!(game.state, GameState::Broken);
    assert_eq!(game.state_detail.as_deref(), Some("half gone"));
    claim(&store, id).unwrap();
    store.release_uninstall(id).unwrap();
    claim(&store, id).unwrap();
}

#[test]
fn another_games_folders_overlap() {
    let store = Store::open_in_memory().unwrap();
    let mut other = game(71);
    other.install_dir = Some("/games/Other".into());
    let other = store.upsert_game(&other).unwrap();
    let id = stored(&store, GameState::Installed);
    job(&store, other, TransferState::Queued);

    for path in ["/games/other", "/games/Other/inside", "/games", "/games/a"] {
        assert!(store.overlaps_other_game(id, path).unwrap(), "{path}");
    }
    assert!(!store.overlaps_other_game(id, "/games/b").unwrap());
    assert!(!store.overlaps_other_game(other, "/games/Other").unwrap());
}
