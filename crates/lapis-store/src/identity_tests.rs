use lapis_domain::{
    CanonicalId, GameSourceKind, GameState, LaunchAction, TransferJob, TransferKind, TransferState,
};
use uuid::Uuid;

use super::*;
use crate::test_support::{at, game};

fn stored(store: &Store, app: u64, state: GameState) -> Uuid {
    let mut entity = game(app);
    entity.state = state;
    store.upsert_game(&entity).unwrap()
}

fn job(store: &Store, game: Uuid, state: TransferState, app: u64) -> TransferJob {
    let mut job = TransferJob::new(TransferKind::Depot, GameSourceKind::Depot, "Game", at(1));
    job.game_id = Some(game);
    job.state = state;
    job.canonical_id = Some(CanonicalId::steam(app));
    store.save_transfer(&job).unwrap();
    job
}

fn new_id(app: u64) -> CanonicalId {
    CanonicalId::steam(app)
}

#[test]
fn a_new_catalog_record_is_inserted_and_never_replaces() {
    let store = Store::open_in_memory().unwrap();
    let mut entity = game(620);
    entity.state = GameState::Catalog;
    let id = store.add_new_game(&entity).unwrap();
    let found = store.game_by_canonical_id(&new_id(620)).unwrap().unwrap();
    assert_eq!((found.id, found.state), (id, GameState::Catalog));
    assert!(found.install_dir.is_none());

    let mut other = game(620);
    other.title = "Another title".into();
    other.state = GameState::Available;
    let refused = store.add_new_game(&other);
    assert!(matches!(refused, Err(StoreError::CanonicalIdInUse { holder, .. }) if holder == id));
    assert_eq!(store.game(id).unwrap().unwrap(), found);

    let mut same_uuid = game(621);
    same_uuid.id = id;
    assert!(matches!(
        store.add_new_game(&same_uuid),
        Err(StoreError::GameExists(g)) if g == id
    ));
    assert_eq!(store.games().unwrap().len(), 1);
}

#[test]
fn a_relink_changes_only_the_canonical_id() {
    let store = Store::open_in_memory().unwrap();
    let mut entity = game(70);
    entity.state = GameState::Installed;
    entity.install_dir = Some("games/hl".into());
    entity.actions = vec![LaunchAction::primary("Play", "hl.exe")];
    entity.user.favorite = true;
    entity.user.description = Some("mine".into());
    let id = store.upsert_game(&entity).unwrap();
    let session = store.start_session(id, "pc", at(1)).unwrap();
    store.end_session(session.id, at(31)).unwrap();
    let before = store.game(id).unwrap().unwrap();
    assert!(before.playtime.total_seconds() > 0);

    let relinked = store.relink_game(id, &new_id(71)).unwrap();

    assert_eq!(relinked.id, id);
    assert_eq!(relinked.canonical_id, new_id(71));
    let after = store.game_by_canonical_id(&new_id(71)).unwrap().unwrap();
    assert_eq!(after, relinked);
    assert!(store.game_by_canonical_id(&new_id(70)).unwrap().is_none());
    let expected = GameEntity {
        canonical_id: new_id(71),
        ..before
    };
    assert_eq!(after, expected);
}

#[test]
fn a_taken_id_and_the_same_id_write_nothing() {
    let store = Store::open_in_memory().unwrap();
    let id = stored(&store, 70, GameState::Available);
    let holder = stored(&store, 71, GameState::Catalog);
    let before = store.games().unwrap();

    assert!(matches!(
        store.relink_game(id, &new_id(71)),
        Err(StoreError::CanonicalIdInUse { holder: h, .. }) if h == holder
    ));
    assert_eq!(store.relink_game(id, &new_id(70)).unwrap().id, id);
    assert_eq!(store.games().unwrap(), before);
    assert!(matches!(
        store.relink_game(Uuid::new_v4(), &new_id(72)),
        Err(StoreError::NotFound { .. })
    ));
}

#[test]
fn a_running_game_an_active_job_and_a_claim_refuse() {
    let store = Store::open_in_memory().unwrap();
    for state in [GameState::Running, GameState::Suspended] {
        let id = stored(&store, 80, state);
        assert!(matches!(
            store.relink_game(id, &new_id(81)),
            Err(StoreError::AlreadyRunning(_))
        ));
        store.delete_game(id).unwrap();
    }

    let id = stored(&store, 82, GameState::Available);
    let queued = job(&store, id, TransferState::Queued, 82);
    assert!(matches!(
        store.relink_game(id, &new_id(83)),
        Err(StoreError::TransferActive(j)) if j == queued.id
    ));
    store.delete_transfer(queued.id).unwrap();

    let queued_game = stored(&store, 84, GameState::Queued);
    assert!(matches!(
        store.relink_game(queued_game, &new_id(85)),
        Err(StoreError::TransferActive(_))
    ));

    store.claim_uninstall(id, &"journal").unwrap();
    assert!(matches!(
        store.relink_game(id, &new_id(83)),
        Err(StoreError::Busy(_))
    ));
    assert_eq!(store.game(id).unwrap().unwrap().canonical_id, new_id(82));
}

#[test]
fn stopped_jobs_follow_the_new_id_and_completed_ones_stay() {
    let store = Store::open_in_memory().unwrap();
    let id = stored(&store, 90, GameState::Available);
    let stopped: Vec<_> = [
        TransferState::Failed,
        TransferState::Cancelled,
        TransferState::Interrupted,
    ]
    .map(|state| job(&store, id, state, 90))
    .into();
    let done = job(&store, id, TransferState::Completed, 90);

    store.relink_game(id, &new_id(91)).unwrap();

    for job in stopped {
        let read = store.transfer(job.id).unwrap().unwrap();
        assert_eq!(read.canonical_id, Some(new_id(91)));
        assert_eq!(read.state, job.state);
    }
    let kept = store.transfer(done.id).unwrap().unwrap();
    assert_eq!(kept.canonical_id, Some(new_id(90)));
}
