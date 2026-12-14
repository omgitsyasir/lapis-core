use lapis_domain::{GameState, ProcessorRecord, ProcessorStatus, SavePathRule, UninstallOptions};

use crate::EngineEvent;
use crate::test_support::{Bed, request, until};

fn files() -> UninstallOptions {
    UninstallOptions {
        files: true,
        ..Default::default()
    }
}

#[tokio::test]
async fn an_uninstall_is_planned_run_and_announced() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();

    let plan = engine.uninstall_plan(id, files()).await.unwrap();
    let report = engine.uninstall_game(id, files()).await.unwrap();

    assert_eq!(report.removed, plan.items);
    assert!(report.safety_save_id.is_some());
    assert_eq!(plan.state_after, Some(GameState::Catalog));
    assert!(!bed.path("games/70").exists());
    until(
        &mut events,
        |e| matches!(e, EngineEvent::GameChanged { game_id } if *game_id == id),
    )
    .await;
    let again = engine.launch(request(id)).await.unwrap_err();
    assert_eq!(again.code, "game.notInstalled");
    engine.shutdown().await;
}

#[tokio::test]
async fn refusals_and_a_claimed_game_have_codes() {
    let bed = Bed::new();
    let id = bed.seed(70, |g| {
        g.install_origin = lapis_domain::InstallOrigin::Adopted;
    });
    let (engine, _) = bed.open().await;

    let refused = engine.uninstall_game(id, files()).await.unwrap_err();
    assert_eq!(refused.code, "uninstall.adoptedInstall");
    bed.store().claim_uninstall(id, &"held").unwrap();
    let busy = engine.launch(request(id)).await.unwrap_err();
    assert_eq!(busy.code, "game.busy");
    let busy = engine.set_version(id, None).await.unwrap_err();
    assert_eq!(busy.code, "game.busy");
    let unknown = engine
        .uninstall_plan(uuid::Uuid::new_v4(), files())
        .await
        .unwrap_err();
    assert_eq!(unknown.code, "game.notFound");
    engine.shutdown().await;
}

#[tokio::test]
async fn an_interrupted_uninstall_is_reported_on_opening() {
    let bed = Bed::new();
    let finished = bed.game(70);
    let cancelled = bed.game(71);
    let store = bed.store();
    let deleting = serde_json::json!({ "phase": "deleting", "options": { "files": true } });
    let preparing = serde_json::json!({ "phase": "preparing", "options": {} });
    store.claim_uninstall(finished, &deleting).unwrap();
    store.claim_uninstall(cancelled, &preparing).unwrap();
    drop(store);

    let (engine, report) = bed.open().await;

    assert_eq!(report.launches.finished_uninstalls, [finished]);
    assert_eq!(report.launches.cancelled_uninstalls, [cancelled]);
    engine.shutdown().await;
}

#[tokio::test]
async fn cache_paths_need_a_folder_of_the_games_own() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let rule = |path: &str| SavePathRule::file(path, vec![]);

    for path in [
        "",
        "%APPDATA%",
        "{InstallDir}",
        "C:/",
        "~",
        "{InstallDir}/*",
        "{InstallDir}/../x",
        "%USERPROFILE%/Documents",
    ] {
        let error = engine.set_cache_paths(id, vec![rule(path)]).await;
        assert_eq!(
            error.unwrap_err().code,
            "library.invalidCachePath",
            "{path}"
        );
    }
    let good = vec![rule("{InstallDir}/shaders"), rule("%LOCALAPPDATA%/Game")];
    engine.set_cache_paths(id, good.clone()).await.unwrap();
    assert_eq!(engine.cache_paths(id).await.unwrap(), good);
    engine.set_cache_paths(id, Vec::new()).await.unwrap();
    assert!(engine.cache_paths(id).await.unwrap().is_empty());
    let unknown = engine.cache_paths(uuid::Uuid::new_v4()).await;
    assert_eq!(unknown.unwrap_err().code, "game.notFound");
    engine.shutdown().await;
}

const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER_SHA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// A game whose processor cached a result for `SHA` and tool `t`, beside a cache entry of
/// another hash and one of the same hash for another tool.
fn cached_game(bed: &Bed) -> uuid::Uuid {
    let output = bed.path(&format!("data/exe-cache/{SHA}/t/game.exe"));
    let id = bed.seed(70, |g| {
        g.processor.enabled = true;
        g.processor.tool_id = Some("t".to_owned());
        g.processor.record = Some(ProcessorRecord {
            status: ProcessorStatus::Applied,
            source_sha256: SHA.to_owned(),
            tool_id: "t".to_owned(),
            output_path: Some(output),
            ran_at: chrono::Utc::now(),
            message: None,
        });
        g.processor.status = ProcessorStatus::Applied;
    });
    bed.put(&format!("data/exe-cache/{SHA}/t/game.exe"), "processed");
    bed.put(
        &format!("data/exe-cache/{SHA}/other/game.exe"),
        "another tool",
    );
    bed.put(
        &format!("data/exe-cache/{OTHER_SHA}/t/game.exe"),
        "another game",
    );
    id
}

#[tokio::test]
async fn uninstalling_the_files_removes_only_the_exe_cache_the_game_recorded() {
    let bed = Bed::new();
    let id = cached_game(&bed);
    let (engine, _) = bed.open().await;

    engine.uninstall_game(id, files()).await.unwrap();

    assert!(!bed.path(&format!("data/exe-cache/{SHA}/t")).exists());
    assert_eq!(
        bed.read(&format!("data/exe-cache/{SHA}/other/game.exe")),
        "another tool"
    );
    assert_eq!(
        bed.read(&format!("data/exe-cache/{OTHER_SHA}/t/game.exe")),
        "another game"
    );
    let game = bed.store().game(id).unwrap().unwrap();
    assert_eq!(game.processor.record, None);
    assert_eq!(game.processor.status, ProcessorStatus::Pending);
    assert!(game.processor.enabled);
    engine.shutdown().await;
}

#[tokio::test]
async fn removing_the_record_removes_its_exe_cache_and_the_hash_folder_when_empty() {
    let bed = Bed::new();
    let id = bed.seed(70, |g| {
        g.processor.record = Some(ProcessorRecord {
            status: ProcessorStatus::Applied,
            source_sha256: SHA.to_owned(),
            tool_id: "t".to_owned(),
            output_path: None,
            ran_at: chrono::Utc::now(),
            message: None,
        });
    });
    bed.put(&format!("data/exe-cache/{SHA}/t/game.exe"), "processed");
    let (engine, _) = bed.open().await;
    let options = UninstallOptions {
        remove_record: true,
        ..Default::default()
    };

    engine.uninstall_game(id, options).await.unwrap();

    assert!(!bed.path(&format!("data/exe-cache/{SHA}")).exists());
    engine.shutdown().await;
}

#[tokio::test]
async fn an_uninstall_that_keeps_the_install_keeps_the_exe_cache() {
    let bed = Bed::new();
    let id = cached_game(&bed);
    let (engine, _) = bed.open().await;
    let saves = UninstallOptions {
        saves: true,
        ..Default::default()
    };

    engine.uninstall_game(id, saves).await.unwrap();

    assert_eq!(
        bed.read(&format!("data/exe-cache/{SHA}/t/game.exe")),
        "processed"
    );
    let game = bed.store().game(id).unwrap().unwrap();
    assert_eq!(game.processor.status, ProcessorStatus::Applied);
    engine.shutdown().await;
}
