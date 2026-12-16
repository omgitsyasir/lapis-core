use std::collections::BTreeMap;

use lapis_domain::{ConnectivityState, GameSource, GameSourceKind, RomEntry};

use super::*;
use crate::test_support::{Bed, request, until};

#[tokio::test]
async fn capabilities_follow_the_connectivity() {
    let bed = Bed::new();
    let id = bed.seed(70, |game| {
        let mut source = GameSource::new(GameSourceKind::Server, "server", "70");
        source.scope = "https://lapis.test".to_owned();
        game.sources = vec![source];
    });
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();
    let offline = engine.game(id).await.unwrap().unwrap().capabilities;
    assert!(offline.can_play && !offline.can_sync_saves);
    assert!(!offline.has_server_tools && !offline.can_share_p2p);

    let online = ConnectivityState::from_probe(Some("https://lapis.test"), true, true, 0);
    engine.set_connectivity(online.clone()).await.unwrap();
    engine.set_connectivity(online).await.unwrap();
    // No Remote asks for the server, so no server flag.
    assert!(
        !engine.games().await.unwrap()[0]
            .capabilities
            .has_server_tools
    );

    engine.set_connectivity(Default::default()).await.unwrap();
    let seen = until(&mut events, |e| *e == EngineEvent::ConnectivityChanged).await;
    assert_eq!(seen.len(), 1);
    // Only the two real changes were reported.
    assert!(events.try_recv().is_ok());
    assert!(events.try_recv().is_err());
    assert!(engine.game(Uuid::new_v4()).await.unwrap().is_none());
    engine.shutdown().await;
}

#[tokio::test]
async fn p2p_sharing_follows_the_daemon_being_reachable() {
    let bed = Bed::new();
    let id = bed.seed(70, |game| game.tree_hash = Some("abc".to_owned()));
    let catalog = bed.seed(71, |game| {
        game.state = lapis_domain::GameState::Catalog;
        game.install_dir = None;
        game.tree_hash = Some("abc".to_owned());
    });
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();
    let shares = |engine: &LapisEngine, id| {
        let engine = engine.clone();
        async move {
            engine
                .game(id)
                .await
                .unwrap()
                .unwrap()
                .capabilities
                .can_share_p2p
        }
    };
    assert!(!shares(&engine, id).await);

    engine.set_p2p_available(true).await.unwrap();
    assert!(shares(&engine, id).await);
    engine.set_p2p_available(true).await.unwrap();
    assert!(!shares(&engine, catalog).await);
    engine.set_p2p_available(false).await.unwrap();
    assert!(!shares(&engine, id).await);

    let seen = until(&mut events, |e| *e == EngineEvent::ConnectivityChanged).await;
    assert_eq!(seen.len(), 1);
    assert!(events.try_recv().is_ok());
    assert!(events.try_recv().is_err());
    engine.shutdown().await;
}

#[tokio::test]
async fn config_profiles_are_replaced_and_nothing_else() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let before = engine.game(id).await.unwrap().unwrap();

    engine.set_config_profiles(id, Vec::new()).await.unwrap();
    let after = engine.game(id).await.unwrap().unwrap();
    assert!(after.config_profiles.is_empty());
    assert_eq!(after.actions, before.actions);
    assert_eq!(after.state, before.state);

    let missing = engine
        .set_config_profiles(Uuid::new_v4(), Vec::new())
        .await
        .unwrap_err();
    assert_eq!(missing.code, "game.notFound");
    engine.shutdown().await;
}

#[tokio::test]
async fn an_emulator_template_runs_the_systems_roms() {
    let bed = Bed::new();
    let id = bed.seed(70, |game| {
        game.roms = vec![RomEntry::new("roms/a.sfc", "SNES")];
    });
    bed.put("games/70/roms/a.sfc", "rom");
    let (engine, _) = bed.open().await;
    let mut launch = request(id);
    launch.rom = Some("roms/a.sfc".to_owned());

    assert!(engine.emulator_template("snes").await.unwrap().is_none());
    let refused = engine.launch(launch.clone()).await.unwrap_err();
    assert_eq!(refused.code, "launch.noEmulator");

    let template = EmulatorTemplate {
        program: "emu.exe".to_owned(),
        args: vec!["{rom}".to_owned()],
        env: BTreeMap::new(),
    };
    engine
        .set_emulator_template("Snes", template.clone())
        .await
        .unwrap();
    let stored = engine.emulator_template("snes").await.unwrap();
    assert_eq!(stored, Some(template));

    engine.launch(launch).await.unwrap();
    let spec = bed.runner.specs().pop().unwrap();
    assert!(spec.program.ends_with("emu.exe"));
    assert!(spec.args[0].ends_with("a.sfc"), "{:?}", spec.args);
    engine.shutdown().await;
}

#[tokio::test]
async fn save_sync_follows_an_instance_of_an_enabled_remote() {
    let rig = crate::test_remote::Rig::build(
        |bed| {
            bed.game(70);
        },
        |_| {},
    )
    .await;
    let engine = rig.engine.clone();
    let syncs = |engine: &LapisEngine| {
        let engine = engine.clone();
        async move { engine.games().await.unwrap()[0].capabilities.can_sync_saves }
    };
    // An enabled Remote without an instance syncs nothing.
    assert!(!syncs(&engine).await);

    rig.add("a").await;
    assert!(syncs(&engine).await);
    let game = engine.games().await.unwrap()[0].clone();
    assert!(
        engine
            .game(game.id)
            .await
            .unwrap()
            .unwrap()
            .capabilities
            .can_sync_saves
    );

    engine
        .set_enabled(crate::test_remote::EXT, false)
        .await
        .unwrap();
    assert!(!syncs(&engine).await);
    engine.shutdown().await;
}
