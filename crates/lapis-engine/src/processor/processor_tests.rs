//! The processor through the engine: the real runner for tools (mock scripts in a temporary
//! folder), the fake one for the game. Every wait polls, none sleeps.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use lapis_domain::{
    GameEntity, GameState, PROCESSOR_SETTINGS_KEY, ProcessorSettings, ProcessorStatus,
    ProcessorTool,
};
use uuid::Uuid;

use super::GameProcessorConfig;
use crate::test_poll::eventually;
use crate::test_support::{Bed, request, until};
use crate::{EngineConfig, EngineEvent, LapisEngine, LocalGameDto, TokioRunner};

/// Appends a line to the file its first argument names.
fn append_tool(bed: &Bed) -> PathBuf {
    let (name, text) = if cfg!(windows) {
        ("append.cmd", "@echo off\r\necho patched>> \"%~1\"\r\n")
    } else {
        ("append.sh", "echo patched >> \"$1\"\n")
    };
    bed.put(&format!("tools/{name}"), text);
    bed.path(&format!("tools/{name}"))
}

fn tool(id: &str, path: PathBuf) -> ProcessorTool {
    ProcessorTool {
        id: id.to_owned(),
        name: format!("Tool {id}"),
        path: path.to_string_lossy().into_owned(),
        args: "{input}".to_owned(),
        ..Default::default()
    }
}

fn config(bed: &Bed) -> EngineConfig {
    let mut config = bed.config();
    config.tool_runner = Some(Arc::new(TokioRunner));
    config
}

async fn open(bed: &Bed) -> LapisEngine {
    LapisEngine::open(config(bed)).await.unwrap().0
}

fn choose(tool: &str) -> GameProcessorConfig {
    GameProcessorConfig {
        enabled: true,
        tool_id: Some(tool.to_owned()),
        exe: None,
    }
}

async fn game(engine: &LapisEngine, id: Uuid) -> GameEntity {
    engine.game(id).await.unwrap().unwrap()
}

async fn status(engine: &LapisEngine, id: Uuid) -> ProcessorStatus {
    game(engine, id).await.processor.status
}

/// A bed with the tool `t` set up and an installed game 70 that has not been processed.
async fn ready() -> (Bed, LapisEngine, Uuid) {
    let bed = Bed::new();
    let id = bed.game(70);
    let engine = open(&bed).await;
    let settings = ProcessorSettings {
        tools: vec![tool("t", append_tool(&bed))],
    };
    engine.set_processor_settings(settings).await.unwrap();
    (bed, engine, id)
}

fn tree(bed: &Bed) -> lapis_domain::TreeHash {
    lapis_fs::hash_tree(&bed.path("games/70")).unwrap().root
}

async fn processed(engine: &LapisEngine, id: Uuid) {
    let wait = || async { status(engine, id).await == ProcessorStatus::Applied };
    eventually("the processor to apply", wait).await;
}

#[tokio::test]
async fn settings_round_trip_and_each_fault_is_refused() {
    let (bed, engine, _) = ready().await;
    let path = append_tool(&bed);
    let stored: ProcessorSettings = bed
        .store()
        .setting(PROCESSOR_SETTINGS_KEY)
        .unwrap()
        .unwrap();
    assert_eq!(engine.processor_settings().await.unwrap(), stored);
    assert_eq!(stored.tools[0].output_pattern, "{exeName}");
    assert_eq!(stored.tools[0].timeout_sec, 120);

    let with = |edit: fn(&mut ProcessorTool)| {
        let mut t = tool("a", path.clone());
        edit(&mut t);
        ProcessorSettings { tools: vec![t] }
    };
    let cases = [
        with(|t| t.id = "Bad Id".into()),
        with(|t| t.name = " ".into()),
        with(|t| t.path = "relative/tool.cmd".into()),
        with(|t| t.path = "/no/such/tool".into()),
        with(|t| t.args = "\"open".into()),
        with(|t| t.args = "{bogus}".into()),
        with(|t| t.output_pattern = "/abs".into()),
        with(|t| t.output_pattern = "../x".into()),
        with(|t| t.output_pattern = "{input}".into()),
        with(|t| t.timeout_sec = 0),
        with(|t| t.timeout_sec = 601),
        ProcessorSettings {
            tools: vec![tool("a", path.clone()), tool("a", path.clone())],
        },
        ProcessorSettings {
            tools: (0..33)
                .map(|i| tool(&format!("t{i}"), path.clone()))
                .collect(),
        },
    ];
    for (n, settings) in cases.into_iter().enumerate() {
        let error = engine.set_processor_settings(settings).await.unwrap_err();
        assert_eq!(error.code, "processor.invalidTool", "case {n}: {error}");
    }
    // Nothing of the refused ones was stored.
    assert_eq!(engine.processor_settings().await.unwrap(), stored);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_games_choice_is_checked_against_the_tools_and_its_folder() {
    let (_bed, engine, id) = ready().await;
    let refused = |c: GameProcessorConfig| {
        let engine = engine.clone();
        async move { engine.set_game_processor(id, c).await.unwrap_err().code }
    };

    assert_eq!(refused(choose("nope")).await, "processor.invalidConfig");
    let enabled_without = GameProcessorConfig {
        enabled: true,
        ..Default::default()
    };
    assert_eq!(refused(enabled_without).await, "processor.invalidConfig");
    for exe in [
        "/abs/game.exe",
        "..\\game.exe",
        "a/../../x.exe",
        "missing.exe",
        "",
    ] {
        let config = GameProcessorConfig {
            exe: Some(exe.to_owned()),
            ..choose("t")
        };
        assert_eq!(refused(config).await, "processor.invalidConfig", "{exe}");
    }
    let unknown = engine.set_game_processor(Uuid::new_v4(), choose("t")).await;
    assert_eq!(unknown.unwrap_err().code, "game.notFound");
    assert_eq!(status(&engine, id).await, ProcessorStatus::Off);
    engine.shutdown().await;
}

#[tokio::test]
async fn choosing_a_tool_processes_in_the_background_and_leaves_the_game_folder_alone() {
    let (bed, engine, id) = ready().await;
    let before = tree(&bed);
    let mut events = engine.subscribe();

    let chosen = engine.set_game_processor(id, choose("t")).await.unwrap();

    assert_eq!(chosen.processor.status, ProcessorStatus::Pending);
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::ProcessorFinished { .. })
    })
    .await;
    let at = |wanted: fn(&EngineEvent) -> bool| seen.iter().position(wanted).unwrap();
    let started = at(|e| matches!(e, EngineEvent::ProcessorStarted { .. }));
    let finished = at(|e| matches!(e, EngineEvent::ProcessorFinished { .. }));
    assert!(started < finished);
    assert!(
        seen.iter()
            .any(|e| matches!(e, EngineEvent::GameChanged { .. }))
    );
    processed(&engine, id).await;
    let record = game(&engine, id).await.processor.record.unwrap();
    assert_eq!(record.status, ProcessorStatus::Applied);
    assert!(fs::read(record.output_path.unwrap()).unwrap().len() > 2);
    assert_eq!(tree(&bed), before);
    assert_eq!(bed.read("games/70/game.exe"), "MZ");
    assert!(!bed.path("games/70/.lapis-vanilla").exists());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_changed_exe_is_processed_again_after_an_edit_but_an_unchanged_one_is_not() {
    let (bed, engine, id) = ready().await;
    engine.set_game_processor(id, choose("t")).await.unwrap();
    processed(&engine, id).await;
    let first = game(&engine, id).await.processor.record.unwrap();

    // Same exe: nothing runs, whatever is edited.
    let actions = game(&engine, id).await.actions;
    engine.set_actions(id, actions.clone()).await.unwrap();
    let mut events = engine.subscribe();
    engine.set_actions(id, actions.clone()).await.unwrap();
    bed.put("games/70/game.exe", "MZ changed");
    engine.set_actions(id, actions).await.unwrap();

    let wait = || async {
        let record = game(&engine, id).await.processor.record;
        record.is_some_and(|r| r.source_sha256 != first.source_sha256)
    };
    eventually("the changed exe to be processed", wait).await;
    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::ProcessorFinished { .. })
    })
    .await;
    let started = seen
        .iter()
        .filter(|e| matches!(e, EngineEvent::ProcessorStarted { .. }))
        .count();
    assert_eq!(started, 1, "{seen:?}");
    engine.shutdown().await;
}

#[tokio::test]
async fn moving_the_install_folder_processes_the_executable_found_there() {
    let (bed, engine, id) = ready().await;
    engine.set_game_processor(id, choose("t")).await.unwrap();
    processed(&engine, id).await;
    let first = game(&engine, id).await.processor.record.unwrap();
    bed.put("elsewhere/game.exe", "MZ other build");

    engine
        .set_install_dir(id, Some(bed.path("elsewhere")))
        .await
        .unwrap();

    let wait = || async {
        let record = game(&engine, id).await.processor.record;
        record.is_some_and(|r| r.source_sha256 != first.source_sha256)
    };
    eventually("the other folder's exe to be processed", wait).await;
    assert_eq!(status(&engine, id).await, ProcessorStatus::Applied);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_launch_processes_a_changed_exe_before_the_game_starts() {
    let (bed, engine, id) = ready().await;
    engine.set_game_processor(id, choose("t")).await.unwrap();
    processed(&engine, id).await;
    let first = game(&engine, id).await.processor.record.unwrap();
    bed.put("games/70/game.exe", "MZ changed behind our back");
    let mut events = engine.subscribe();

    engine.launch(request(id)).await.unwrap();

    let seen = until(&mut events, |e| {
        matches!(e, EngineEvent::GameStarted { .. })
    })
    .await;
    let at = |wanted: fn(&EngineEvent) -> bool| seen.iter().position(wanted).unwrap();
    let started = at(|e| matches!(e, EngineEvent::ProcessorStarted { .. }));
    let finished = at(|e| matches!(e, EngineEvent::ProcessorFinished { .. }));
    let game_started = at(|e| matches!(e, EngineEvent::GameStarted { .. }));
    assert!(started < finished && finished < game_started, "{seen:?}");
    let record = game(&engine, id).await.processor.record.unwrap();
    assert_ne!(record.source_sha256, first.source_sha256);
    // The processed bytes are in place while the game runs.
    assert!(
        bed.read("games/70/game.exe")
            .starts_with("MZ changed behind our back")
    );
    assert!(bed.read("games/70/game.exe").len() > "MZ changed behind our back".len());

    bed.runner.exit(0);
    until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;
    assert_eq!(bed.read("games/70/game.exe"), "MZ changed behind our back");
    assert!(!bed.path("games/70/.lapis-vanilla").exists());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_disabled_processor_has_status_off_and_mounts_nothing() {
    let (bed, engine, id) = ready().await;
    let chosen = engine.set_game_processor(id, choose("t")).await.unwrap();
    assert_eq!(chosen.processor.status, ProcessorStatus::Pending);
    processed(&engine, id).await;
    let off = GameProcessorConfig {
        enabled: false,
        ..choose("t")
    };
    let off = engine.set_game_processor(id, off).await.unwrap();
    assert_eq!(off.processor.status, ProcessorStatus::Off);
    let mut events = engine.subscribe();

    engine.launch(request(id)).await.unwrap();

    assert_eq!(bed.read("games/70/game.exe"), "MZ");
    assert!(game(&engine, id).await.overlay.layers.is_empty());
    bed.runner.exit(0);
    let seen = until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, EngineEvent::ProcessorStarted { .. }))
    );
    let rerun = engine.rerun_processor(id).await.unwrap_err();
    assert_eq!(rerun.code, "processor.notConfigured");
    engine.shutdown().await;
}

#[tokio::test]
async fn a_rerun_ignores_the_cache_and_clearing_it_resets_the_status() {
    let (bed, engine, id) = ready().await;
    engine.set_game_processor(id, choose("t")).await.unwrap();
    processed(&engine, id).await;
    let first = game(&engine, id).await.processor.record.unwrap();
    let cache = first
        .output_path
        .clone()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let sibling = bed.path(&format!(
        "data/exe-cache/{}/other/keep.txt",
        first.source_sha256
    ));
    fs::create_dir_all(sibling.parent().unwrap()).unwrap();
    fs::write(&sibling, "another tool's").unwrap();
    // A result that is gone from the cache is not noticed by a rerun, which makes it again.
    fs::remove_file(first.output_path.as_ref().unwrap()).unwrap();

    let record = engine.rerun_processor(id).await.unwrap();

    assert_eq!(record.status, ProcessorStatus::Applied);
    assert!(record.ran_at >= first.ran_at);
    assert!(record.output_path.as_ref().unwrap().is_file());
    assert_eq!(
        game(&engine, id).await.processor.record.as_ref(),
        Some(&record)
    );

    let cleared = engine.clear_processor_cache(id).await.unwrap();

    assert!(!cache.exists());
    assert!(sibling.is_file());
    assert_eq!(cleared.processor.status, ProcessorStatus::Pending);
    assert_eq!(cleared.processor.record, None);
    // Again, with nothing there.
    engine.clear_processor_cache(id).await.unwrap();
    let off = GameProcessorConfig::default();
    engine.set_game_processor(id, off).await.unwrap();
    let cleared = engine.clear_processor_cache(id).await.unwrap();
    assert_eq!(cleared.processor.status, ProcessorStatus::Off);
    engine.shutdown().await;
}

#[tokio::test]
async fn rerun_and_clear_are_refused_while_the_game_runs() {
    let (bed, engine, id) = ready().await;
    engine.set_game_processor(id, choose("t")).await.unwrap();
    processed(&engine, id).await;
    engine.launch(request(id)).await.unwrap();
    assert_eq!(game(&engine, id).await.state, GameState::Running);

    let rerun = engine.rerun_processor(id).await.unwrap_err();
    let clear = engine.clear_processor_cache(id).await.unwrap_err();
    let choice = engine
        .set_game_processor(id, choose("t"))
        .await
        .unwrap_err();

    assert_eq!(rerun.code, "game.running");
    assert_eq!(clear.code, "game.running");
    assert_eq!(choice.code, "game.running");
    assert_eq!(status(&engine, id).await, ProcessorStatus::Applied);
    bed.runner.exit(0);
    eventually("the game to end", || async {
        game(&engine, id).await.state == GameState::Installed
    })
    .await;
    engine.shutdown().await;
}

#[tokio::test]
async fn a_game_that_is_not_installed_here_cannot_be_rerun() {
    let (_bed, engine, id) = ready().await;
    engine.set_game_processor(id, choose("t")).await.unwrap();
    processed(&engine, id).await;
    engine
        .uninstall_game(
            id,
            lapis_domain::UninstallOptions {
                files: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();

    let error = engine.rerun_processor(id).await.unwrap_err();

    assert_eq!(error.code, "game.notInstalled");
    engine.shutdown().await;
}

#[tokio::test]
async fn a_local_game_can_be_added_and_chosen_for_processing() {
    let (bed, engine, _) = ready().await;
    bed.put("mine/App.exe", "MZ-mine");
    let dto = LocalGameDto {
        title: "Mine".to_owned(),
        install_dir: bed.path("mine"),
        canonical_id: None,
        actions: vec![lapis_domain::LaunchAction::primary("Play", "App.exe")],
        roms: Vec::new(),
        save_paths: Vec::new(),
        metadata: Default::default(),
    };
    let added = engine.add_local_game(dto).await.unwrap();
    assert_eq!(added.processor.status, ProcessorStatus::Off);

    let chosen = engine
        .set_game_processor(added.id, choose("t"))
        .await
        .unwrap();

    assert_eq!(chosen.processor.tool_id.as_deref(), Some("t"));
    processed(&engine, added.id).await;
    assert_eq!(bed.read("mine/App.exe"), "MZ-mine");
    engine.shutdown().await;
}
