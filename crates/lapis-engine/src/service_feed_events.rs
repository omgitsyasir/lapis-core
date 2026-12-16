//! What a `Service` is told of a run (Since 0.1.0-beta.10): the params of each `event`
//! notification. Every timestamp is a Unix-millisecond integer in a member ending in `Ms`.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde_json::{Map, Number, Value, json};
use uuid::Uuid;

/// What the engine knows of a run on this device, as the services are told of it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FeedRun {
    pub run_id: Uuid,
    pub started_at_ms: i64,
    /// The processes of the run, the launched one first.
    pub pids: Vec<u32>,
    pub attributes: BTreeMap<String, String>,
    /// The params of the latest `richPresence`, for a service that starts later.
    pub presence: Option<Value>,
}

/// One notification: its type, the game it is about (the key of coalescing) and its params.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Note {
    pub kind: &'static str,
    pub game_id: Option<Uuid>,
    pub params: Value,
}

pub(crate) fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

fn note(kind: &'static str, game_id: Uuid, mut members: Value) -> Note {
    if let Some(map) = members.as_object_mut() {
        map.insert("type".into(), json!(kind));
        map.insert("gameId".into(), json!(game_id));
    }
    Note {
        kind,
        game_id: Some(game_id),
        params: members,
    }
}

pub(crate) fn run_started(game_id: Uuid, run: &FeedRun) -> Note {
    let members = json!({
        "runId": run.run_id,
        "pids": run.pids,
        "startedAtMs": run.started_at_ms,
        "attributes": run.attributes,
    });
    note("runStarted", game_id, members)
}

pub(crate) fn run_ended(game_id: Uuid, run: &FeedRun, ended_at_ms: i64, seconds: u64) -> Note {
    let members = json!({
        "runId": run.run_id,
        "endedAtMs": ended_at_ms,
        "sessionSeconds": seconds,
    });
    note("runEnded", game_id, members)
}

pub(crate) fn pids_changed(game_id: Uuid, run: &FeedRun) -> Note {
    note(
        "runPidsChanged",
        game_id,
        json!({"runId": run.run_id, "pids": run.pids}),
    )
}

pub(crate) fn attributes_changed(game_id: Uuid, run: &FeedRun) -> Note {
    let members = json!({"runId": run.run_id, "attributes": run.attributes});
    note("runAttributesChanged", game_id, members)
}

/// `fields` is the whole map as published; an empty one says the presence was cleared.
pub(crate) fn rich_presence(
    game_id: Uuid,
    run_id: Uuid,
    platform: &str,
    status: Option<&str>,
    fields: &BTreeMap<String, String>,
) -> Note {
    let mut members = Map::new();
    members.insert("runId".into(), json!(run_id));
    members.insert("platform".into(), json!(platform));
    if let Some(status) = status {
        members.insert("status".into(), json!(status));
    }
    members.insert("fields".into(), json!(fields));
    note("richPresence", game_id, Value::Object(members))
}

pub(crate) fn stats_updated(
    game_id: Uuid,
    platform: &str,
    stats: &BTreeMap<String, Number>,
) -> Note {
    note(
        "statsUpdated",
        game_id,
        json!({"platform": platform, "stats": stats}),
    )
}

pub(crate) fn achievement_unlocked(
    game_id: Uuid,
    api_name: &str,
    display_name: Option<String>,
    unlocked_at: DateTime<Utc>,
    source: Option<&str>,
) -> Note {
    let mut members = Map::new();
    members.insert("apiName".into(), json!(api_name));
    if let Some(name) = display_name {
        members.insert("displayName".into(), json!(name));
    }
    members.insert("unlockedAtMs".into(), json!(unlocked_at.timestamp_millis()));
    if let Some(source) = source {
        members.insert("source".into(), json!(source));
    }
    note("achievementUnlocked", game_id, Value::Object(members))
}

pub(crate) fn game_changed(game_id: Uuid) -> Note {
    note("gameChanged", game_id, json!({}))
}

pub(crate) fn settings_changed(game_id: Uuid) -> Note {
    note("gameExtensionSettingsChanged", game_id, json!({}))
}

/// What the outbox tells a service that lost events: how many, over one episode.
pub(crate) fn events_dropped(count: u64) -> Note {
    Note {
        kind: "eventsDropped",
        game_id: None,
        params: json!({"type": "eventsDropped", "count": count}),
    }
}
