use std::sync::Arc;

use lapis_domain::{DiagnosticFilter, SavePathRule};
use serde_json::{Value, json};

use super::*;
use crate::RefreshOptions;
use crate::test_refresh::{Describers, bare, game, open};
use crate::test_support::Bed;

const KEY: &str = "metadata:steam";

fn hint(path: &str, reason: &str) -> Value {
    json!({"rule": {"path": path}, "reason": reason})
}

#[test]
fn each_bad_hint_is_dropped_and_named() {
    let mut saves = vec![
        hint("%APPDATA%/Game", "from the store"),
        json!({"rule": {"path": 7}, "reason": "x"}),
        json!(7),
        hint("%DOCUMENTS%/My Games", "too wide"),
        hint("%APPDATA%/Game", "again"),
        hint("/etc/game", "absolute"),
        hint("C:/Games/x", "a drive"),
        json!({"rule": {"path": "Saves", "workingDir": "../up"}, "reason": "climbs"}),
        hint("%APPDATA%/Other", "  "),
        hint("%APPDATA%/Long", &"r".repeat(257)),
    ];
    saves.extend((0..40).map(|i| hint(&format!("%APPDATA%/G{i}"), "many")));
    let configs = vec![
        hint("{InstallDir}/game.ini", "config"),
        hint("{InstallDir}/{StoreUserId}/game.ini", "store token"),
        hint("$XDG_CONFIG_HOME/*", "too wide"),
        hint("{InstallDir}/game.ini", "duplicate"),
    ];
    let mut skipped = Vec::new();
    let hints = check_hints(KEY, Some(saves), Some(configs), &mut skipped);

    let kept = hints.save_paths.unwrap();
    assert_eq!(kept.len(), 32);
    assert_eq!(kept[0].rule, SavePathRule::file("%APPDATA%/Game", vec![]));
    assert_eq!(kept[0].reason, "metadata:steam: from the store");
    assert_eq!(kept[31].rule.path, "%APPDATA%/G30");
    let configs = hints.config_paths.unwrap();
    assert_eq!(configs.len(), 1);
    assert_eq!(configs[0].reason, "metadata:steam: config");
    for label in [
        "savePathHints:1",
        "savePathHints:2",
        "savePathHints:%DOCUMENTS%/My Games",
        "savePathHints:/etc/game",
        "savePathHints:C:/Games/x",
        "savePathHints:Saves",
        "savePathHints:%APPDATA%/Other",
        "savePathHints:%APPDATA%/Long",
        "savePathHints:%APPDATA%/G31",
        "configPathHints:{InstallDir}/{StoreUserId}/game.ini",
        "configPathHints:$XDG_CONFIG_HOME/*",
        "configPathHints:{InstallDir}/game.ini",
    ] {
        assert!(skipped.iter().any(|s| s == label), "{label}: {skipped:?}");
    }
    assert_eq!(hints.dropped, skipped.len());
    assert_eq!(hints.dropped, 10 + 8 + 3);
}

#[test]
fn an_omitted_member_is_none_and_an_empty_one_clears() {
    let mut skipped = Vec::new();
    let hints = check_hints(KEY, None, Some(Vec::new()), &mut skipped);
    assert!(hints.save_paths.is_none());
    assert_eq!(hints.config_paths, Some(Vec::new()));
    assert_eq!(hints.dropped, 0);
}

#[tokio::test]
async fn hints_are_stored_never_applied_and_dropped_ones_reported_once() {
    let bed = Bed::new();
    let id = bed.seed(70, bare);
    let sidecars = Arc::new(Describers::default());
    let engine = open(&bed, &sidecars).await;
    sidecars.answer(
        json!({
            "savePaths": [{"path": "%APPDATA%/Game"}],
            "savePathHints": [hint("%APPDATA%/Game/Cloud", "cloud saves"),
                              hint("%PUBLIC%", "too wide"), json!("bad")],
            "configPathHints": [hint("{InstallDir}/cfg/*.ini", "settings")],
        }),
        &[],
    );
    let result = engine.refresh_metadata(id, RefreshOptions::default()).await;
    let result = result.unwrap();
    assert!(
        result
            .skipped
            .contains(&"savePathHints:%PUBLIC%".to_owned())
    );
    assert!(result.skipped.contains(&"savePathHints:2".to_owned()));
    let found = game(&engine, id).await;
    assert_eq!(
        found.save_paths,
        [SavePathRule::file("%APPDATA%/Game", vec![])]
    );
    assert_eq!(found.suggested_save_paths.len(), 1);
    assert_eq!(
        found.suggested_save_paths[0].reason,
        "metadata:steam: cloud saves"
    );
    assert_eq!(
        found.suggested_config_paths[0].rule.path,
        "{InstallDir}/cfg/*.ini"
    );
    let filter = DiagnosticFilter {
        game: Some(id),
        ..Default::default()
    };
    let logged = engine.diagnostics(filter).await.unwrap();
    let dropped: Vec<_> = logged
        .iter()
        .filter(|d| d.code == "metadata.hintsDropped")
        .collect();
    assert_eq!(dropped.len(), 1);
    assert!(
        dropped[0].message.starts_with("2 "),
        "{}",
        dropped[0].message
    );

    let suggested = engine.suggestions(id).await.unwrap();
    assert_eq!(suggested.save_paths, found.suggested_save_paths);
    assert_eq!(suggested.config_paths[0], found.suggested_config_paths[0]);
    let probed = engine
        .probe_game_folder(crate::ProbeTarget::Game(id))
        .await
        .unwrap();
    assert_eq!(probed.suggested_save_paths, found.suggested_save_paths);

    sidecars.answer(json!({}), &[]);
    engine
        .refresh_metadata(id, RefreshOptions::default())
        .await
        .unwrap();
    let kept = game(&engine, id).await;
    assert_eq!(kept.suggested_save_paths, found.suggested_save_paths);

    sidecars.answer(json!({"savePathHints": []}), &[]);
    engine
        .refresh_metadata(id, RefreshOptions::default())
        .await
        .unwrap();
    let cleared = game(&engine, id).await;
    assert!(cleared.suggested_save_paths.is_empty());
    assert_eq!(cleared.suggested_config_paths, found.suggested_config_paths);
    assert_eq!(cleared.save_paths, found.save_paths);
    engine.shutdown().await;
}
