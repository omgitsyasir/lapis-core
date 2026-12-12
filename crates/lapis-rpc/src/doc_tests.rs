//! The examples in the protocol's description are read by the real parser.

use serde_json::Value;

use crate::parse::parse;
use crate::{ClientMessage, PROTOCOL_VERSION};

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
            ClientMessage::SaveFlush { .. } => "saveFlush",
            ClientMessage::SuspendRequest { .. } => "suspendRequest",
        });
    }
    methods.dedup();
    assert_eq!(methods.len(), 6, "{methods:?}");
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
