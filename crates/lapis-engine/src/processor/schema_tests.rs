//! The DTOs and events, serialized, against `protocol/v1/lapis-processor.schema.json`.

use chrono::{TimeZone, Utc};
use lapis_domain::{
    GameProcessor, ProcessorRecord, ProcessorSettings, ProcessorStatus, ProcessorTool,
};
use lapis_launch::{LaunchNotice, ProcessorTrigger};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::GameProcessorConfig;
use crate::EngineEvent;

const SCHEMA: &str = include_str!("../../../../protocol/v1/lapis-processor.schema.json");

fn validator(definition: &str) -> jsonschema::Validator {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    let wrapper = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$defs": schema["$defs"],
        "$ref": format!("#/$defs/{definition}"),
    });
    jsonschema::validator_for(&wrapper).unwrap()
}

fn errors(definition: &str, instance: &Value) -> Vec<String> {
    let validator = validator(definition);
    let found = validator.iter_errors(instance);
    found
        .map(|e| format!("{}: {e}", e.instance_path()))
        .collect()
}

fn check(definition: &str, value: &impl Serialize) -> Value {
    let instance = serde_json::to_value(value).unwrap();
    let found = errors(definition, &instance);
    assert!(found.is_empty(), "{found:#?}\n{instance}");
    instance
}

fn tool() -> ProcessorTool {
    ProcessorTool {
        id: "patcher-1".into(),
        name: "Patcher".into(),
        path: "/opt/patcher".into(),
        args: "{input} \"{output}\"".into(),
        ..Default::default()
    }
}

fn record(status: ProcessorStatus) -> ProcessorRecord {
    let applied = status == ProcessorStatus::Applied;
    ProcessorRecord {
        status,
        source_sha256: "ab".repeat(32),
        tool_id: "patcher-1".into(),
        output_path: applied.then(|| "/data/exe-cache/ab/patcher-1/Game.exe".into()),
        ran_at: Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap(),
        message: (!applied).then(|| "why".into()),
    }
}

#[test]
fn tools_and_settings_validate() {
    let value = check("ProcessorTool", &tool());
    assert_eq!(value["outputPattern"], "{exeName}");
    assert_eq!(value["timeoutSec"], 120);
    let settings = ProcessorSettings {
        tools: vec![tool()],
    };
    check("ProcessorSettings", &settings);
    check("ProcessorSettings", &ProcessorSettings::default());
    // What a client may leave out.
    assert!(
        errors(
            "ProcessorTool",
            &json!({"id": "a", "name": "A", "path": "/x"})
        )
        .is_empty()
    );
    assert!(
        !errors(
            "ProcessorTool",
            &json!({"id": "A", "name": "A", "path": "/x"})
        )
        .is_empty()
    );
    assert!(
        !errors(
            "ProcessorTool",
            &json!({"id": "a", "name": "A", "path": "/x", "x": 1})
        )
        .is_empty()
    );
    assert!(
        !errors(
            "ProcessorTool",
            &json!({"id": "a", "name": "A", "path": "/x", "timeoutSec": 0})
        )
        .is_empty()
    );
}

#[test]
fn a_game_choice_and_its_processor_validate() {
    let config = GameProcessorConfig {
        enabled: true,
        tool_id: Some("patcher-1".into()),
        exe: Some("bin/Game.exe".into()),
    };
    check("GameProcessorConfig", &config);
    check("GameProcessorConfig", &GameProcessorConfig::default());

    let mut game = GameProcessor::default();
    check("GameProcessor", &game);
    for status in [
        ProcessorStatus::Applied,
        ProcessorStatus::NotNeeded,
        ProcessorStatus::Failed,
    ] {
        game.enabled = true;
        game.tool_id = Some("patcher-1".into());
        game.record = Some(record(status));
        game.refresh_status();
        let value = check("GameProcessor", &game);
        assert_eq!(value["record"]["status"], value["status"]);
    }
    game.record = None;
    game.refresh_status();
    assert_eq!(check("GameProcessor", &game)["status"], "pending");
}

#[test]
fn every_record_status_validates() {
    for status in [
        ProcessorStatus::Applied,
        ProcessorStatus::NotNeeded,
        ProcessorStatus::Failed,
    ] {
        check("ProcessorRecord", &record(status));
    }
    let mut bad = serde_json::to_value(record(ProcessorStatus::Applied)).unwrap();
    bad["sourceSha256"] = json!("ABC");
    assert!(!errors("ProcessorRecord", &bad).is_empty());
}

#[test]
fn the_events_and_the_notice_validate() {
    let game_id = Uuid::new_v4();
    for trigger in [
        ProcessorTrigger::Auto,
        ProcessorTrigger::Launch,
        ProcessorTrigger::Rerun,
    ] {
        let started = EngineEvent::ProcessorStarted {
            game_id,
            tool_id: "patcher-1".into(),
            trigger,
        };
        let value = check("ProcessorStartedEvent", &started);
        assert_eq!(value["type"], "processorStarted");
    }
    let finished = EngineEvent::ProcessorFinished {
        game_id,
        record: record(ProcessorStatus::Failed),
    };
    assert_eq!(
        check("ProcessorFinishedEvent", &finished)["type"],
        "processorFinished"
    );

    let notice = LaunchNotice::ProcessorSkipped {
        code: "processor.pathOwned".into(),
        reason: "owned".into(),
    };
    assert_eq!(
        check("ProcessorSkippedNotice", &notice)["type"],
        "processorSkipped"
    );
}
