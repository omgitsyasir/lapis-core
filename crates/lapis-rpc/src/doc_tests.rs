//! The examples in the protocol's description are read by the real parser.

use serde_json::Value;

use crate::parse::parse;
use crate::protocol::notification;
use crate::types::{AchievementDetails, AchievementUnlockedNotice};
use crate::{ClientMessage, Notification, PROTOCOL_VERSION};

const DOCUMENT: &str = include_str!("../../../protocol/v1/lapis-ipc.md");
const SCHEMA: &str = include_str!("../../../protocol/v1/lapis-ipc.schema.json");

#[test]
fn every_example_of_a_client_parses() {
    let mut methods = Vec::new();
    for line in DOCUMENT.lines().filter_map(|l| l.strip_prefix("> ")) {
        let incoming = parse(line.as_bytes());
        assert!(incoming.id.is_some(), "{line}");
        methods.push(match incoming.message.expect(line) {
            ClientMessage::Hello {
                protocol_version, ..
            } => {
                assert_eq!(protocol_version, Some(u64::from(PROTOCOL_VERSION)));
                "hello"
            }
            ClientMessage::UserIdentity(_) => "userIdentity",
            ClientMessage::AchievementUnlocked(_) => "achievementUnlocked",
            ClientMessage::RichPresence(_) => "richPresence",
            ClientMessage::SaveFlush(_) => "saveFlush",
            ClientMessage::SuspendRequest(_) => "suspendRequest",
            ClientMessage::StatsUpdated(_) => "statsUpdated",
            ClientMessage::SessionInfo => "sessionInfo",
            ClientMessage::AchievementSummary => "achievementSummary",
            ClientMessage::TakeSnapshot(_) => "takeSnapshot",
            ClientMessage::SetRunAttribute(_) => "setRunAttribute",
        });
    }
    methods.sort_unstable();
    methods.dedup();
    assert_eq!(methods.len(), 11, "{methods:?}");
}

#[test]
fn the_enriched_notification_is_what_the_engine_writes() {
    let told = Notification::AchievementUnlocked(AchievementUnlockedNotice {
        api_name: "ACH_FIRST_BLOOD".into(),
        unlocked_at: "2026-01-02T03:04:05Z".into(),
        details: AchievementDetails {
            name: Some("First blood".into()),
            description: Some("Win a fight".into()),
            rarity: Some("Rare".into()),
            icon_path: Some(
                "/home/ada/.lapis/media/6f1c2f0e-8a57-4a1c-9b55-0d8f4a2b7c11/achievements/icon.png"
                    .into(),
            ),
        },
    });
    let written: Value = serde_json::from_slice(&notification(&told)).unwrap();
    let shown = DOCUMENT.lines().filter_map(|l| l.strip_prefix("< "));
    let shown = shown.filter_map(|l| serde_json::from_str::<Value>(l).ok());
    assert!(shown.into_iter().any(|line| line == written), "{written}");
}

#[test]
fn the_rest_is_json() {
    for line in DOCUMENT.lines().filter_map(|l| l.strip_prefix("< ")) {
        let value: Value = serde_json::from_str(line).expect(line);
        assert_eq!(value["jsonrpc"], "2.0");
    }
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    assert!(schema["$defs"]["request"].is_object());
}
