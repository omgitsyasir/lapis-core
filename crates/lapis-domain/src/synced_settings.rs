//! Settings maps that sync key by key: a game's settings for an extension, an extension's
//! non-secret config and a host's settings (`protocol/v1/lapis-sync.md` §3.8). Pure helpers:
//! how a key is carried, which names are valid and how two maps differ.

use serde_json::{Map, Value};
use uuid::Uuid;

use crate::extension::is_safe_name;
use crate::{OpChange, OpKind};

/// The longest settings key, in bytes.
pub const MAX_SETTING_KEY_BYTES: usize = 128;
/// The most keys one host's settings may hold.
pub const MAX_HOST_SETTINGS_KEYS: usize = 256;
/// The most bytes one host-setting value may take as JSON.
pub const MAX_HOST_SETTING_BYTES: usize = 16 * 1024;
/// The longest host name, in bytes.
pub const MAX_HOST_NAME_BYTES: usize = 64;

/// What is wrong with the settings of a host.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HostSettingsProblem {
    /// A bad host name or key.
    #[error("invalid settings at {}", .paths.join(", "))]
    Invalid { paths: Vec<String> },

    /// Too many keys or a value that is too large.
    #[error("settings too large at {}", .paths.join(", "))]
    TooLarge { paths: Vec<String> },
}

/// The op field of a settings key: one RFC 6901 reference token, so `a/b` is `/a~1b`.
/// `None` for the empty key, which has no field.
pub fn setting_field(key: &str) -> Option<String> {
    (!key.is_empty()).then(|| format!("/{}", key.replace('~', "~0").replace('/', "~1")))
}

/// The inverse of [`setting_field`]; `None` unless `field` is exactly one token with valid
/// escapes.
pub fn setting_key(field: &str) -> Option<String> {
    let token = field.strip_prefix('/')?;
    if token.is_empty() || token.contains('/') {
        return None;
    }
    let mut key = String::with_capacity(token.len());
    let mut chars = token.chars();
    while let Some(c) = chars.next() {
        if c != '~' {
            key.push(c);
            continue;
        }
        match chars.next() {
            Some('0') => key.push('~'),
            Some('1') => key.push('/'),
            _ => return None,
        }
    }
    Some(key)
}

/// The entity of a `gameExtensionSettings` op.
pub fn game_extension_settings_entity(game_id: &str, extension_id: &str) -> String {
    format!("{game_id}/{}", extension_id.to_ascii_lowercase())
}

/// The entity of an `extensionConfig` op.
pub fn extension_config_entity(extension_id: &str) -> String {
    extension_id.to_ascii_lowercase()
}

/// Whether `entity` is well formed for a settings `kind`; other kinds are not checked.
pub fn check_settings_entity(kind: OpKind, entity: &str) -> Result<(), String> {
    match kind {
        OpKind::GameExtensionSettings => {
            let (game, extension) = entity
                .split_once('/')
                .ok_or("entity is not <game>/<extension>")?;
            if Uuid::parse_str(game).is_err() || game != game.to_ascii_lowercase() {
                return Err("entity does not start with a game id".into());
            }
            check_extension_id(extension)
        }
        OpKind::ExtensionConfig => check_extension_id(entity),
        OpKind::HostSettings => check_host_name(entity),
        _ => Ok(()),
    }
}

fn check_extension_id(id: &str) -> Result<(), String> {
    if id != id.to_ascii_lowercase() || !is_safe_name(id, b".-_") {
        return Err("entity names no lowercase extension id".into());
    }
    Ok(())
}

/// Whether `host` is 1 to 64 bytes of `^[a-z][a-z0-9.-]*$`.
pub fn check_host_name(host: &str) -> Result<(), String> {
    let mut bytes = host.bytes();
    let valid = host.len() <= MAX_HOST_NAME_BYTES
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-');
    if valid {
        Ok(())
    } else {
        Err("a host name is 1 to 64 bytes of a-z, 0-9, '.' and '-', starting with a letter".into())
    }
}

/// The ops that turn `old` into `new`, in key order: a `Set` for an added or changed key,
/// a `Tombstone` for a removed one, nothing for an equal one.
pub fn diff_settings(
    old: &Map<String, Value>,
    new: &Map<String, Value>,
) -> Vec<(String, OpChange)> {
    let mut changes: Vec<(String, OpChange)> = new
        .iter()
        .filter(|(key, value)| old.get(*key) != Some(*value))
        .map(|(key, value)| (key.clone(), OpChange::Set(value.clone())))
        .collect();
    changes.extend(
        old.keys()
            .filter(|key| !new.contains_key(*key))
            .map(|key| (key.clone(), OpChange::Tombstone)),
    );
    changes.sort_by(|a, b| a.0.cmp(&b.0));
    changes
}

/// `base` with every top-level key of `over` replacing its own: a `null` overlays as `null`
/// and an array or object replaces the whole value.
pub fn overlay_settings(
    mut base: Map<String, Value>,
    over: &Map<String, Value>,
) -> Map<String, Value> {
    for (key, value) in over {
        base.insert(key.clone(), value.clone());
    }
    base
}

/// Whether the settings `result` of `host` are within the limits.
pub fn check_host_settings(
    host: &str,
    result: &Map<String, Value>,
) -> Result<(), HostSettingsProblem> {
    if check_host_name(host).is_err() {
        return Err(HostSettingsProblem::Invalid {
            paths: vec!["/host".into()],
        });
    }
    let pointer = |key: &str| format!("/{}", key.replace('~', "~0").replace('/', "~1"));
    let bad_keys: Vec<String> = result
        .keys()
        .filter(|key| {
            key.is_empty() || key.len() > MAX_SETTING_KEY_BYTES || key.chars().any(char::is_control)
        })
        .map(|key| pointer(key))
        .collect();
    if !bad_keys.is_empty() {
        return Err(HostSettingsProblem::Invalid { paths: bad_keys });
    }
    if result.len() > MAX_HOST_SETTINGS_KEYS {
        return Err(HostSettingsProblem::TooLarge {
            paths: vec!["/".into()],
        });
    }
    let big: Vec<String> = result
        .iter()
        .filter(|(_, value)| {
            serde_json::to_vec(value).map_or(usize::MAX, |b| b.len()) > MAX_HOST_SETTING_BYTES
        })
        .map(|(key, _)| pointer(key))
        .collect();
    if big.is_empty() {
        Ok(())
    } else {
        Err(HostSettingsProblem::TooLarge { paths: big })
    }
}

#[cfg(test)]
#[path = "synced_settings_tests.rs"]
mod tests;
