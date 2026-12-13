use lapis_domain::{GameSource, GameSourceKind, GameState, SetupStatus};
use lapis_store::NEEDS_ACTION;
use uuid::Uuid;

use crate::test_support::{Bed, until};
use crate::{EngineEvent, LapisEngine};

/// A catalog game with or without an action, and a folder with something in it.
fn catalog(bed: &Bed, app: u64, actions: bool) -> Uuid {
    bed.seed(app, |g| {
        g.state = GameState::Catalog;
        g.install_dir = None;
        if !actions {
            g.actions.clear();
        }
    })
}

fn setup(game: &lapis_domain::GameEntity) -> SetupStatus {
    game.capabilities.setup
}

#[tokio::test]
async fn a_folder_makes_a_catalog_game_installed_or_staged() {
    let bed = Bed::new();
    let (ready, bare) = (catalog(&bed, 1, true), catalog(&bed, 2, false));
    bed.put("found/a/data.bin", "0123456789");
    bed.put("found/b/data.bin", "0123456789");
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();

    let game = engine
        .set_install_dir(ready, Some(bed.path("found/a")))
        .await
        .unwrap();
    assert_eq!(game.state, GameState::Installed);
    assert_eq!(setup(&game), SetupStatus::Ready);
    assert_eq!(game.install_size_bytes, Some(10));
    assert_eq!(game.tree_hash, None);
    until(&mut events, |e| {
        *e == EngineEvent::GameChanged { game_id: ready }
    })
    .await;

    let game = engine
        .set_install_dir(bare, Some(bed.path("found/b")))
        .await
        .unwrap();
    assert_eq!(game.state, GameState::Staged);
    assert_eq!(game.state_detail.as_deref(), Some(NEEDS_ACTION));
    assert_eq!(setup(&game), SetupStatus::NeedsSetup);
    engine.shutdown().await;
}

#[tokio::test]
async fn bad_folders_and_busy_games_are_refused() {
    let bed = Bed::new();
    let a = catalog(&bed, 1, true);
    let other = catalog(&bed, 2, true);
    bed.put("found/a/data.bin", "x");
    bed.put("found/file.txt", "x");
    let (engine, _) = bed.open().await;
    engine
        .set_install_dir(a, Some(bed.path("found/a")))
        .await
        .unwrap();
    let code = |result: crate::Result<lapis_domain::GameEntity>| result.unwrap_err().code;

    for path in [
        bed.path("found/missing"),
        bed.path("found/file.txt"),
        "relative".into(),
    ] {
        let refused = engine.set_install_dir(other, Some(path)).await;
        assert_eq!(code(refused), "game.invalidInstallDir");
    }
    for path in [bed.path("found/a"), bed.path("found/a")] {
        let taken = engine.set_install_dir(other, Some(path)).await;
        assert_eq!(code(taken), "game.installDirTaken");
    }
    let unknown = engine
        .set_install_dir(Uuid::new_v4(), Some(bed.path("found/a")))
        .await;
    assert_eq!(code(unknown), "game.notFound");

    bed.store().claim_uninstall(other, &"held").unwrap();
    let busy = engine.set_install_dir(other, None).await;
    assert_eq!(code(busy), "game.busy");
    engine.shutdown().await;
}

#[tokio::test]
async fn a_running_or_transferring_game_is_refused() {
    let bed = Bed::new();
    let running = bed.game(1);
    let queued = bed.game(2);
    bed.put("found/a/data.bin", "x");
    let (engine, _) = bed.open().await;
    engine
        .launch(crate::test_support::request(running))
        .await
        .unwrap();
    // Recovery would have undone it before the engine opened.
    let make_queued = |g: &mut lapis_domain::GameEntity| {
        g.state = GameState::Queued;
        Ok(())
    };
    bed.store().edit_game(queued, make_queued).unwrap();

    let refused = engine
        .set_install_dir(running, Some(bed.path("found/a")))
        .await;
    assert_eq!(refused.unwrap_err().code, "game.running");
    let refused = engine.set_install_dir(running, None).await;
    assert_eq!(refused.unwrap_err().code, "game.running");
    let refused = engine
        .set_install_dir(queued, Some(bed.path("found/a")))
        .await;
    assert_eq!(refused.unwrap_err().code, "transfer.active");
    bed.runner.exit(0);
    engine.shutdown().await;
}

#[tokio::test]
async fn clearing_keeps_the_files_and_leaves_catalog_or_available() {
    let bed = Bed::new();
    let local = bed.seed(1, |g| {
        let dir = g.install_dir.clone().unwrap();
        g.sources = vec![GameSource::new(
            GameSourceKind::Local,
            "manual",
            dir.to_string_lossy(),
        )];
        g.install_size_bytes = Some(5);
        g.tree_hash = Some("tree:blake3:ab".to_owned());
    });
    let served = bed.seed(2, |g| {
        let dir = g.install_dir.clone().unwrap();
        g.sources = vec![
            GameSource::new(GameSourceKind::Local, "manual", dir.to_string_lossy()),
            GameSource::new(GameSourceKind::Server, "lapis-server", "2"),
        ];
    });
    let (engine, _) = bed.open().await;

    let game = engine.set_install_dir(local, None).await.unwrap();
    assert_eq!(game.state, GameState::Catalog);
    assert!(game.install_dir.is_none() && game.install_size_bytes.is_none());
    assert!(game.tree_hash.is_none());
    assert_eq!(setup(&game), SetupStatus::NotInstalled);
    assert_eq!(bed.read("games/1/save/slot"), "before");

    let game = engine.set_install_dir(served, None).await.unwrap();
    assert_eq!(game.state, GameState::Available);
    engine.shutdown().await;
}

#[tokio::test]
async fn the_size_leaves_out_the_vanilla_folder() {
    let bed = Bed::new();
    let id = bed.seed(1, |g| g.install_size_bytes = None);
    let none = catalog(&bed, 2, true);
    bed.put("games/1/data/nested.bin", "12345");
    bed.put("games/1/.lapis-vanilla/files/big.bin", &"x".repeat(100));
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();

    let size = engine.recalculate_install_size(id).await.unwrap();
    let on_disk: u64 = ["save/slot", "video.ini", "game.exe", "data/nested.bin"]
        .iter()
        .map(|p| {
            std::fs::metadata(bed.path(&format!("games/1/{p}")))
                .unwrap()
                .len()
        })
        .sum();
    assert_eq!(size, on_disk);
    let stored = engine.game(id).await.unwrap().unwrap();
    assert_eq!(stored.install_size_bytes, Some(size));
    until(&mut events, |e| {
        *e == EngineEvent::GameChanged { game_id: id }
    })
    .await;

    let absent = engine.recalculate_install_size(none).await.unwrap_err();
    assert_eq!(absent.code, "game.notInstalled");
    engine.shutdown().await;
}

#[tokio::test]
async fn the_exact_total_of_a_known_folder() {
    let bed = Bed::new();
    let id = catalog(&bed, 1, true);
    bed.put("found/a/ten", "0123456789");
    bed.put("found/a/sub/five", "01234");
    bed.put("found/a/.lapis-vanilla/files/hundred", &"x".repeat(100));
    let (engine, _) = bed.open().await;
    engine
        .set_install_dir(id, Some(bed.path("found/a")))
        .await
        .unwrap();
    assert_eq!(engine.recalculate_install_size(id).await.unwrap(), 15);
    let game: LapisEngine = engine.clone();
    assert_eq!(
        game.game(id).await.unwrap().unwrap().install_size_bytes,
        Some(15)
    );
    engine.shutdown().await;
}
