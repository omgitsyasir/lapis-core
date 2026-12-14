use chrono::{TimeZone, Utc};

use super::*;
use crate::*;

fn tool(id: &str) -> ProcessorTool {
    ProcessorTool {
        id: id.into(),
        name: "Patcher".into(),
        path: "/opt/patcher".into(),
        args: "{input} {output}".into(),
        ..Default::default()
    }
}

fn record(status: ProcessorStatus, sha: &str, tool_id: &str) -> ProcessorRecord {
    ProcessorRecord {
        status,
        source_sha256: sha.into(),
        tool_id: tool_id.into(),
        output_path: None,
        ran_at: Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap(),
        message: None,
    }
}

fn chosen(record: Option<ProcessorRecord>) -> GameProcessor {
    GameProcessor {
        enabled: true,
        tool_id: Some("t".into()),
        record,
        ..Default::default()
    }
}

#[test]
fn a_tool_has_documented_defaults() {
    let tool: ProcessorTool = serde_json::from_str(r#"{"id":"a"}"#).unwrap();

    assert_eq!(tool.output_pattern, "{exeName}");
    assert_eq!(tool.timeout_sec, 120);
    assert_eq!(ProcessorTool::default(), {
        let mut t = ProcessorTool::default();
        t.id.clear();
        t
    });
}

#[test]
fn status_follows_the_choice_and_the_record() {
    let mut p = GameProcessor::default();
    p.refresh_status();
    assert_eq!(p.status, ProcessorStatus::Off);

    let mut p = chosen(None);
    p.refresh_status();
    assert_eq!(p.status, ProcessorStatus::Pending);

    for status in [
        ProcessorStatus::Applied,
        ProcessorStatus::NotNeeded,
        ProcessorStatus::Failed,
    ] {
        let mut p = chosen(Some(record(status, "a", "t")));
        p.refresh_status();
        assert_eq!(p.status, status);
    }

    let mut p = chosen(Some(record(ProcessorStatus::Applied, "a", "other")));
    p.refresh_status();
    assert_eq!(p.status, ProcessorStatus::Pending);

    let mut p = chosen(Some(record(ProcessorStatus::Applied, "a", "t")));
    p.enabled = false;
    p.refresh_status();
    assert_eq!(p.status, ProcessorStatus::Off);
}

#[test]
fn only_a_changed_executable_or_tool_needs_a_run() {
    let status = |s| record(s, "a", "t");
    assert!(chosen(None).needs_run("a"));
    assert!(chosen(Some(record(ProcessorStatus::Applied, "a", "x"))).needs_run("a"));
    assert!(chosen(Some(status(ProcessorStatus::Applied))).needs_run("b"));
    for s in [
        ProcessorStatus::Applied,
        ProcessorStatus::NotNeeded,
        ProcessorStatus::Failed,
    ] {
        assert!(!chosen(Some(status(s))).needs_run("a"), "{s:?}");
    }
    let mut off = chosen(None);
    off.enabled = false;
    assert!(!off.needs_run("a"));
    let mut none = chosen(None);
    none.tool_id = None;
    assert!(!none.needs_run("a"));
}

fn game_with(dir: &str, actions: Vec<LaunchAction>) -> GameEntity {
    let mut game = GameEntity::new(CanonicalId::steam(70), "G");
    game.install_dir = Some(dir.into());
    game.actions = actions;
    game
}

fn action(exe: &str, primary: bool, kind: ActionKind) -> LaunchAction {
    LaunchAction {
        executable: exe.into(),
        is_primary: primary,
        kind,
        ..Default::default()
    }
}

#[test]
fn the_default_exe_is_the_primary_game_action() {
    let game = game_with(
        "/games/g",
        vec![
            action("first.exe", false, ActionKind::Game),
            action("setup.exe", true, ActionKind::Tool),
            action(".\\bin\\main.exe", true, ActionKind::Game),
        ],
    );
    assert_eq!(
        default_processor_exe(&game).as_deref(),
        Some("bin/main.exe")
    );

    let game = game_with(
        "/games/g",
        vec![
            action("setup.exe", true, ActionKind::Tool),
            action("first.exe", false, ActionKind::Game),
            action("second.exe", false, ActionKind::Game),
        ],
    );
    assert_eq!(default_processor_exe(&game).as_deref(), Some("first.exe"));

    let game = game_with("/g", vec![action("setup.exe", true, ActionKind::Tool)]);
    assert_eq!(default_processor_exe(&game), None);
    assert_eq!(default_processor_exe(&game_with("/g", Vec::new())), None);
}

#[test]
fn an_absolute_exe_counts_only_inside_the_install_folder() {
    let one = |dir: &str, exe: &str| {
        default_processor_exe(&game_with(dir, vec![action(exe, true, ActionKind::Game)]))
    };
    assert_eq!(
        one("/games/g", "/games/g/bin/a.exe").as_deref(),
        Some("bin/a.exe")
    );
    assert_eq!(one("/games/g/", "/games/g/a.exe").as_deref(), Some("a.exe"));
    assert_eq!(one("/games/g", "/games/gx/a.exe"), None);
    assert_eq!(one("/games/g", "/other/a.exe"), None);
    assert_eq!(one("/games/g", "/games/g"), None);
    assert_eq!(
        one(r"C:\Games\G", r"c:\games\g\bin\a.exe").as_deref(),
        Some("bin/a.exe")
    );
    assert_eq!(one(r"C:\Games\G", r"D:\Games\G\a.exe"), None);
    assert_eq!(one("/g", ""), None);
}

#[test]
fn json_is_camel_case_and_old_documents_load_with_it_off() {
    let mut p = chosen(Some(ProcessorRecord {
        output_path: Some("/cache/x".into()),
        message: Some("m".into()),
        ..record(ProcessorStatus::NotNeeded, "ab", "t")
    }));
    p.exe = Some("a.exe".into());
    p.refresh_status();
    let json = serde_json::to_value(&p).unwrap();

    assert_eq!(json["toolId"], "t");
    assert_eq!(json["status"], "notNeeded");
    assert_eq!(json["record"]["sourceSha256"], "ab");
    assert_eq!(json["record"]["outputPath"], "/cache/x");
    assert_eq!(json["record"]["toolId"], "t");
    assert!(json["record"]["ranAt"].is_string());
    assert_eq!(serde_json::from_value::<GameProcessor>(json).unwrap(), p);

    let tool = serde_json::to_value(tool("a")).unwrap();
    assert_eq!(tool["outputPattern"], "{exeName}");
    assert_eq!(tool["timeoutSec"], 120);

    let game = GameEntity::new(CanonicalId::steam(1), "G");
    let mut old = serde_json::to_value(&game).unwrap();
    old.as_object_mut().unwrap().remove("processor");
    let loaded: GameEntity = serde_json::from_value(old).unwrap();
    assert_eq!(loaded.processor.status, ProcessorStatus::Off);
    assert!(!loaded.processor.enabled);
    assert_eq!(loaded.processor.record, None);
}

#[test]
fn statuses_serialize_in_camel_case() {
    let names: Vec<String> = [
        ProcessorStatus::Applied,
        ProcessorStatus::NotNeeded,
        ProcessorStatus::Failed,
        ProcessorStatus::Off,
        ProcessorStatus::Pending,
    ]
    .iter()
    .map(|s| {
        serde_json::to_value(s)
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned()
    })
    .collect();
    assert_eq!(names, ["applied", "notNeeded", "failed", "off", "pending"]);
}
