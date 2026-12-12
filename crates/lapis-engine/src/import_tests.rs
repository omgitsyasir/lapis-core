use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use lapis_domain::{GameMetadata, LaunchAction};

use super::*;
use crate::EngineEvent;
use crate::test_support::{Bed, Builtin, request, until};

fn local(dir: PathBuf) -> LocalGameDto {
    LocalGameDto {
        title: "Mine".into(),
        install_dir: dir,
        canonical_id: None,
        actions: vec![LaunchAction::primary("Play", "game.exe")],
        roms: Vec::new(),
        save_paths: Vec::new(),
        metadata: GameMetadata::default(),
    }
}

/// Every file and folder under `root`, with each file's contents.
fn listing(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut found = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let contents = path.is_file().then(|| fs::read(&path).unwrap());
            if path.is_dir() {
                pending.push(path.clone());
            }
            found.insert(path, contents);
        }
    }
    found
}

#[tokio::test]
async fn a_folder_is_added_without_being_touched_and_launches() {
    let bed = Bed::new();
    bed.put("mine/game.exe", "MZ");
    bed.put("mine/data/level", "1234");
    let before = listing(&bed.path("mine"));
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();

    let game = engine.add_local_game(local(bed.path("mine"))).await;
    let game = game.unwrap();
    assert_eq!(game.state, GameState::Installed);
    assert_eq!(game.install_origin, InstallOrigin::Adopted);
    assert_eq!(game.canonical_id.namespace(), "local");
    assert_eq!(game.install_size_bytes, Some(6));
    assert_eq!(game.sources[0].driver_key, "manual");
    assert_eq!(game.sources[0].kind, GameSourceKind::Local);
    let changed = |e: &EngineEvent| matches!(e, EngineEvent::GameChanged { .. });
    assert_eq!(until(&mut events, changed).await.len(), 2);

    engine.launch(request(game.id)).await.unwrap();
    bed.runner.exit(0);
    until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;
    assert_eq!(listing(&bed.path("mine")), before);
    engine.shutdown().await;
}

#[tokio::test]
async fn folders_and_ids_that_would_collide_are_refused() {
    let bed = Bed::new();
    let id = bed.game(70);
    bed.put("home/notes", "");
    bed.put("mine/sub/game.exe", "MZ");
    bed.put("a-file", "");
    let (engine, _) = bed.open().await;
    let root = bed.dir.path().ancestors().last().unwrap().to_path_buf();
    let add = async |game| engine.add_local_game(game).await.unwrap_err().code;

    for dir in [
        PathBuf::from("mine"),
        bed.path("missing"),
        bed.path("a-file"),
        bed.path("mine/sub/.."),
        root,
        bed.path("home"),
        bed.dir.path().to_path_buf(),
        bed.path("data"),
        bed.path("data/config-profiles"),
    ] {
        let code = add(local(dir.clone())).await;
        assert_eq!(code, "game.invalidInstallDir", "{}", dir.display());
    }

    for dir in ["games/70", "games/70/save", "games"] {
        let code = add(local(bed.path(dir))).await;
        assert_eq!(code, "game.installDirTaken", "{dir}");
    }
    let mut again = local(bed.path("mine"));
    again.canonical_id = Some(CanonicalId::steam(70));
    assert_eq!(add(again).await, "game.exists");

    let games = engine.games().await.unwrap();
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].id, id);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_record_with_no_install_takes_the_folder_over() {
    let bed = Bed::new();
    let mut known = GameEntity::new(CanonicalId::steam(71), "Known");
    known.playtime.record_session("pc", chrono::Utc::now(), 90);
    let id = bed.store().upsert_game(&known).unwrap();
    bed.put("mine/game.exe", "MZ");
    let (engine, _) = bed.open().await;

    let mut game = local(bed.path("mine"));
    game.canonical_id = Some(CanonicalId::steam(71));
    game.actions.clear();
    let added = engine.add_local_game(game).await.unwrap();

    assert_eq!((added.id, added.title.as_str()), (id, "Known"));
    assert_eq!(added.state, GameState::Staged);
    assert_eq!(added.state_detail.as_deref(), Some(NEEDS_ACTION));
    assert_eq!(added.playtime.total_seconds(), 90);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_transfer_does_not_write_over_an_added_folder() {
    let bed = Bed::new();
    bed.put("games/72/game.exe", "mine");
    let mut config = bed.config();
    config.providers = vec![Builtin::new("depot", false)];
    let (engine, _) = LapisEngine::open(config).await.unwrap();
    let mut game = local(bed.path("games/72"));
    game.canonical_id = Some(CanonicalId::steam(72));
    let added = engine.add_local_game(game).await.unwrap();
    let before = listing(&bed.path("games"));

    let refused = engine.enqueue(bed.transfer(72, "depot")).await;

    assert_eq!(refused.unwrap_err().code, "transfer.adoptedInstall");
    assert_eq!(listing(&bed.path("games")), before);
    assert_eq!(engine.game(added.id).await.unwrap().unwrap(), added);
    assert!(engine.jobs(10).await.unwrap().is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_linked_install_folder_is_refused() {
    let bed = Bed::new();
    bed.put("real/game.exe", "MZ");
    let (real, linked) = (bed.path("real"), bed.path("linked"));
    // A junction on Windows: unlike a symlink it needs no privilege.
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&real, &linked).is_ok();
    #[cfg(windows)]
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .args([&linked, &real])
        .output()
        .is_ok_and(|out| out.status.success());
    if !made {
        return;
    }
    let (engine, _) = bed.open().await;

    let refused = engine.add_local_game(local(linked)).await;

    assert_eq!(refused.unwrap_err().code, "game.invalidInstallDir");
    assert!(engine.games().await.unwrap().is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_transfers_staging_folder_is_no_games_folder() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;
    bed.put("games/.Lapis-Staging/job/game.exe", "MZ");
    let game = local(bed.path("games/.Lapis-Staging/job"));

    let refused = engine.add_local_game(game).await.unwrap_err();

    assert_eq!(refused.code, "game.invalidInstallDir");
    engine.shutdown().await;
}
