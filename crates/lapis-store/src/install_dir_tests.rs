use lapis_domain::{
    GameSource, GameSourceKind, GameState, LaunchAction, TransferJob, TransferKind, TransferState,
};

use super::*;
use crate::NEEDS_ACTION;
use crate::test_support::{at, game};

fn set(dir: &str) -> InstallDirChange {
    InstallDirChange::Set {
        dir: dir.into(),
        size_bytes: 42,
        found: ProtectionInfo::default(),
    }
}

fn stored(store: &Store, app: u64, state: GameState, actions: bool) -> Uuid {
    let mut entity = game(app);
    entity.state = state;
    if actions {
        entity.actions = vec![LaunchAction::primary("Play", "game.exe")];
    }
    store.upsert_game(&entity).unwrap()
}

#[test]
fn a_catalog_game_becomes_installed_or_staged() {
    let store = Store::open_in_memory().unwrap();
    let with = stored(&store, 1, GameState::Catalog, true);
    let none = stored(&store, 2, GameState::Catalog, false);

    let a = store.set_install_dir(with, set("/games/a")).unwrap();
    assert_eq!(a.state, GameState::Installed);
    assert_eq!(a.install_size_bytes, Some(42));
    assert_eq!(a.install_origin, InstallOrigin::Adopted);
    assert!(a.tree_hash.is_none() && a.state_detail.is_none());

    let b = store.set_install_dir(none, set("/games/b")).unwrap();
    assert_eq!(b.state, GameState::Staged);
    assert_eq!(b.state_detail.as_deref(), Some(NEEDS_ACTION));
}

#[test]
fn a_move_rewrites_the_local_source_and_clears_the_hash() {
    let store = Store::open_in_memory().unwrap();
    let mut entity = game(3);
    entity.state = GameState::Installed;
    entity.actions = vec![LaunchAction::primary("Play", "game.exe")];
    entity.install_dir = Some("/games/old".into());
    entity.tree_hash = Some("tree:blake3:ab".into());
    entity.sources = vec![GameSource::new(
        GameSourceKind::Local,
        "manual",
        "/games/old",
    )];
    let id = store.upsert_game(&entity).unwrap();

    let moved = store.set_install_dir(id, set("/games/new")).unwrap();
    assert_eq!(moved.sources[0].external_key, "/games/new");
    assert_eq!(moved.install_dir, Some("/games/new".into()));
    assert!(moved.tree_hash.is_none());
    assert_eq!(moved.install_origin, InstallOrigin::Transfer);
}

#[test]
fn refusals() {
    let store = Store::open_in_memory().unwrap();
    let a = stored(&store, 1, GameState::Catalog, true);
    store.set_install_dir(a, set("/games/a")).unwrap();
    let b = stored(&store, 2, GameState::Catalog, true);
    for dir in ["/games/a", "/games/A/inside", "/games"] {
        assert!(matches!(
            store.set_install_dir(b, set(dir)),
            Err(StoreError::InstallDirTaken(_))
        ));
    }

    let running = stored(&store, 3, GameState::Running, true);
    assert!(matches!(
        store.set_install_dir(running, set("/games/r")),
        Err(StoreError::AlreadyRunning(_))
    ));
    assert!(matches!(
        store.set_install_dir(running, InstallDirChange::Clear),
        Err(StoreError::AlreadyRunning(_))
    ));

    let queued = stored(&store, 4, GameState::Queued, true);
    assert!(matches!(
        store.set_install_dir(queued, set("/games/q")),
        Err(StoreError::TransferActive(_))
    ));

    let jobbed = stored(&store, 5, GameState::Available, true);
    let mut job = TransferJob::new(TransferKind::Depot, GameSourceKind::Depot, "G", at(1));
    job.game_id = Some(jobbed);
    job.state = TransferState::Running;
    store.save_transfer(&job).unwrap();
    assert!(matches!(
        store.set_install_dir(jobbed, set("/games/j")),
        Err(StoreError::TransferActive(_))
    ));

    assert!(matches!(
        store.set_install_dir(Uuid::new_v4(), set("/games/x")),
        Err(StoreError::NotFound { .. })
    ));
}

#[test]
fn clearing_leaves_catalog_or_available() {
    let store = Store::open_in_memory().unwrap();
    let mut entity = game(6);
    entity.state = GameState::Installed;
    entity.install_dir = Some("/games/six".into());
    entity.install_size_bytes = Some(9);
    entity.tree_hash = Some("tree:blake3:ab".into());
    entity.sources = vec![GameSource::new(
        GameSourceKind::Local,
        "manual",
        "/games/six",
    )];
    let id = store.upsert_game(&entity).unwrap();
    let cleared = store.set_install_dir(id, InstallDirChange::Clear).unwrap();
    assert_eq!(cleared.state, GameState::Catalog);
    assert!(cleared.install_dir.is_none() && cleared.install_size_bytes.is_none());
    assert!(cleared.tree_hash.is_none() && cleared.sources.is_empty());

    let mut entity = game(7);
    entity.state = GameState::Installed;
    entity.install_dir = Some("/games/seven".into());
    entity.sources = vec![
        GameSource::new(GameSourceKind::Local, "manual", "/games/seven"),
        GameSource::new(GameSourceKind::Server, "lapis-server", "7"),
    ];
    let id = store.upsert_game(&entity).unwrap();
    let cleared = store.set_install_dir(id, InstallDirChange::Clear).unwrap();
    assert_eq!(cleared.state, GameState::Available);
    assert_eq!(cleared.sources.len(), 1);
}
