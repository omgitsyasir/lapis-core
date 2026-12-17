//! Sorting received ops before anything is applied (`protocol/v1/lapis-sync.md` §3, §9): an
//! op is applied, held back until this build understands it, or can never be applied.

use lapis_domain::{
    AchievementDefinition, AchievementProgress, DevicePlaytime, FriendField, MAX_ENTITY_BYTES,
    OP_SCHEMA, OpKind, SaveNodeValue, SyncOp, check_settings_entity, is_blob_hex, op_field_allowed,
    save_node_id, setting_key,
};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use crate::merge_profiles::ProfileValue;
use crate::merge_sessions::SessionValue;

/// What to do with an op.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Class {
    Apply(OpKind),
    /// Kept for a build that knows it.
    Deferred(&'static str),
    /// Kept, never applied.
    Invalid(String),
}

pub(crate) fn classify(op: &SyncOp) -> Class {
    if op.schema > OP_SCHEMA {
        return Class::Deferred("newerSchema");
    }
    let Some(kind) = OpKind::parse(&op.kind) else {
        return Class::Deferred("unknownKind");
    };
    if kind == OpKind::Friend && FriendField::names_unknown_field(&op.entity) {
        return Class::Deferred("unknownField");
    }
    if !op_field_allowed(kind, &op.field) {
        return Class::Invalid(format!(
            "field '{}' is not allowed for {}",
            op.field, op.kind
        ));
    }
    match check(kind, op) {
        Ok(()) => Class::Apply(kind),
        Err(reason) => Class::Invalid(reason),
    }
}

/// The game an op depends on, when it has one.
pub(crate) fn game_of(op: &SyncOp) -> Option<Uuid> {
    let kind = OpKind::parse(&op.kind)?;
    let from_value = || {
        let id = op.value.as_ref()?.get("gameId")?.as_str()?;
        Uuid::parse_str(id).ok()
    };
    match kind {
        OpKind::Game | OpKind::Alias | OpKind::AchievementDefinitions => {
            Uuid::parse_str(&op.entity).ok()
        }
        OpKind::Playtime | OpKind::Achievement | OpKind::SaveHead => {
            Uuid::parse_str(op.entity.split_once('/')?.0).ok()
        }
        OpKind::Session | OpKind::ConfigProfile | OpKind::SaveNode => from_value(),
        OpKind::GameExtensionSettings => Uuid::parse_str(op.entity.split_once('/')?.0).ok(),
        OpKind::SaveLabel
        | OpKind::Device
        | OpKind::ExtensionConfig
        | OpKind::HostSettings
        | OpKind::UserKey
        | OpKind::DeviceCertificate
        | OpKind::DeviceRevocation
        | OpKind::JoinRequest
        | OpKind::JoinGrant
        | OpKind::Profile
        | OpKind::IdentitySettings
        | OpKind::KeyRotation
        | OpKind::Friend
        | OpKind::FriendToken
        | OpKind::Invite
        | OpKind::RevokedTokens => None,
    }
}

fn parse<T: serde::de::DeserializeOwned>(op: &SyncOp, what: &str) -> Result<T, String> {
    let value = set_value(op)?;
    serde_json::from_value(value.clone()).map_err(|error| format!("not a {what}: {error}"))
}

fn set_value(op: &SyncOp) -> Result<&Value, String> {
    match (&op.value, op.tombstone) {
        (Some(value), _) => Ok(value),
        _ => Err(format!("a {} op can't be a tombstone", op.kind)),
    }
}

fn uuid_entity(op: &SyncOp) -> Result<Uuid, String> {
    Uuid::parse_str(&op.entity).map_err(|_| "entity is not a game id".to_owned())
}

/// `<uuid>/<rest>` as the game and the rest.
fn split_entity(op: &SyncOp) -> Result<(Uuid, &str), String> {
    let (game, rest) = op.entity.split_once('/').ok_or("entity has no '/'")?;
    let game = Uuid::parse_str(game).map_err(|_| "entity does not start with a game id")?;
    if rest.is_empty() {
        return Err("entity names nothing after the game".to_owned());
    }
    Ok((game, rest))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AliasValue {
    into: Option<Uuid>,
    apart_from: Option<Uuid>,
}

#[derive(Deserialize)]
struct HeadValue {
    node: String,
}

fn check(kind: OpKind, op: &SyncOp) -> Result<(), String> {
    match kind {
        OpKind::Game => {
            uuid_entity(op)?;
            match (&op.value, op.field.is_empty()) {
                (Some(value), true) if !value.is_object() => {
                    Err("a game create must be an object".to_owned())
                }
                _ => Ok(()),
            }
        }
        OpKind::Alias => {
            uuid_entity(op)?;
            let value: AliasValue = parse(op, "alias")?;
            match (value.into, value.apart_from) {
                (Some(_), _) | (None, Some(_)) => Ok(()),
                (None, None) => Err("an alias names neither into nor apartFrom".to_owned()),
            }
        }
        OpKind::Playtime => {
            let (_, device) = split_entity(op)?;
            if device != op.device_id {
                return Err("only the device itself writes its playtime".to_owned());
            }
            parse::<DevicePlaytime>(op, "playtime").map(drop)
        }
        OpKind::AchievementDefinitions => {
            uuid_entity(op)?;
            parse::<Vec<AchievementDefinition>>(op, "list of achievement definitions").map(drop)
        }
        OpKind::Achievement => {
            split_entity(op)?;
            let device = op.field.strip_prefix("/devices/");
            if device != Some(op.device_id.as_str()) {
                return Err("only the device itself writes its progress".to_owned());
            }
            parse::<AchievementProgress>(op, "achievement progress").map(drop)
        }
        OpKind::Session => {
            uuid_entity(op)?;
            let session: SessionValue = parse(op, "session")?;
            if session.device_id != op.device_id {
                return Err("only the device itself writes its sessions".to_owned());
            }
            Ok(())
        }
        OpKind::ConfigProfile => {
            uuid_entity(op)?;
            match &op.value {
                Some(_) => parse::<ProfileValue>(op, "config profile")?.check(),
                None => Ok(()),
            }
        }
        OpKind::SaveNode => {
            if !is_blob_hex(&op.entity) {
                return Err("entity is not a node id".to_owned());
            }
            let node: SaveNodeValue = parse(op, "save node")?;
            if !is_blob_hex(&node.manifest) {
                return Err("the manifest is not a blob name".to_owned());
            }
            if save_node_id(&node.game_id, &node.manifest, &node.parents) != op.entity {
                return Err("the node id is not the hash of its content".to_owned());
            }
            Ok(())
        }
        OpKind::SaveLabel => {
            if !is_blob_hex(&op.entity) {
                return Err("entity is not a node id".to_owned());
            }
            match set_value(op)?.get("label") {
                Some(Value::String(_) | Value::Null) => Ok(()),
                _ => Err("a save label needs a string or null label".to_owned()),
            }
        }
        OpKind::SaveHead => {
            let (_, device) = split_entity(op)?;
            if device != op.device_id {
                return Err("only the device itself writes its save head".to_owned());
            }
            let head: HeadValue = parse(op, "save head")?;
            if is_blob_hex(&head.node) {
                Ok(())
            } else {
                Err("the head is not a node id".to_owned())
            }
        }
        OpKind::GameExtensionSettings | OpKind::ExtensionConfig | OpKind::HostSettings => {
            check_settings_entity(kind, &op.entity)?;
            // Any value is fine, `null` included: a map this build doesn't understand passes
            // through, and only local writes are checked against a schema.
            setting_key(&op.field)
                .map(drop)
                .ok_or_else(|| format!("field '{}' is not one key", op.field))
        }
        OpKind::UserKey
        | OpKind::DeviceCertificate
        | OpKind::DeviceRevocation
        | OpKind::JoinRequest
        | OpKind::JoinGrant
        | OpKind::Profile
        | OpKind::IdentitySettings
        | OpKind::KeyRotation
        | OpKind::FriendToken
        | OpKind::Invite
        | OpKind::RevokedTokens => {
            // The identity kinds are never removed: a tombstone would hide signed state.
            // Only the mailbox kinds are tombstoned, when a request ends.
            if kind.is_signed() {
                set_value(op)?;
            }
            // The store never reads a signature or a sealed key: the engine verifies what it
            // reads. Here only the shape of the op is checked.
            if op.entity.is_empty() || op.entity.len() > MAX_ENTITY_BYTES {
                return Err("entity is empty or longer than 512 bytes".to_owned());
            }
            if !op.field.is_empty() {
                return Err("an identity op names only its entity".to_owned());
            }
            Ok(())
        }
        OpKind::Friend => {
            let (user, field) =
                FriendField::parse_entity(&op.entity).ok_or("entity is not '<userId>/<field>'")?;
            match &op.value {
                Some(value) => field
                    .check_for(&user, value)
                    .map_err(|error| error.to_string()),
                None => Ok(()),
            }
        }
        OpKind::Device => match &op.value {
            Some(_) if op.entity != op.device_id => {
                Err("only the device itself writes its entry".to_owned())
            }
            Some(value) if !value.is_object() => Err("a device entry must be an object".to_owned()),
            _ => Ok(()),
        },
    }
}

#[cfg(test)]
#[path = "merge_signed_tests.rs"]
mod signed_tests;
#[cfg(test)]
#[path = "merge_classify_tests.rs"]
mod tests;
