//! User media overrides as blob references (`protocol/v1/lapis-sync.md` §1, §4): a `Local`
//! override travels as `{"blob", "sizeBytes", "mediaType"}` and is written back as a `Local`
//! path on the receiving device.

use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{BlobRef, is_blob_hex};

/// The `/user` fields that hold media.
pub const USER_MEDIA_FIELDS: &[&str] = &[
    "/user/icon",
    "/user/cover",
    "/user/background",
    "/user/logo",
    "/user/screenshots",
    "/user/trailers",
];

/// File extension (as the engine stores it) and media type of each image kind.
const TYPES: &[(&str, &str)] = &[
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("webp", "image/webp"),
    ("gif", "image/gif"),
    ("ico", "image/x-icon"),
];

/// The media type of an image file extension, in any case.
pub fn media_type_of(extension: &str) -> Option<&'static str> {
    let extension = extension.to_ascii_lowercase();
    TYPES
        .iter()
        .find(|(ext, _)| *ext == extension)
        .map(|(_, media_type)| *media_type)
}

/// The extension a received file of `media_type` is stored under.
pub fn extension_of(media_type: &str) -> Option<&'static str> {
    TYPES
        .iter()
        .find(|(_, known)| *known == media_type)
        .map(|(ext, _)| *ext)
}

/// Turns every `Local` override in `value` that names a blob file and has its size into a
/// reference. One without a size, or with another kind of name, stays as it is.
pub fn media_to_refs(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if let Some(blob) = local_as_ref(map) {
                if let Ok(replacement) = serde_json::to_value(blob) {
                    *value = replacement;
                }
            } else {
                map.values_mut().for_each(media_to_refs);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(media_to_refs),
        _ => {}
    }
}

fn local_as_ref(map: &Map<String, Value>) -> Option<BlobRef> {
    if map.get("kind")?.as_str()? != "local" {
        return None;
    }
    let path = map.get("path")?.as_str()?;
    let size_bytes = map.get("sizeBytes")?.as_u64()?;
    let name = path.rsplit('/').next()?;
    let (blob, extension) = name.split_once('.')?;
    if !is_blob_hex(blob) || path.split('/').count() < 2 {
        return None;
    }
    Some(BlobRef {
        blob: blob.to_owned(),
        size_bytes,
        media_type: Some(media_type_of(extension)?.to_owned()),
    })
}

/// Turns every reference in `value` into a `Local` override of game `game_id`:
/// `<gameId>/user/<blob>.<ext>`. A bad reference, an unknown media type, or a `Local` that
/// arrived from elsewhere is an error naming what is wrong.
pub fn media_from_refs(game_id: &Uuid, value: &mut Value) -> Result<(), String> {
    match value {
        Value::Object(map) if map.contains_key("blob") => {
            let blob: BlobRef = serde_json::from_value(Value::Object(map.clone()))
                .map_err(|error| format!("not a blob reference: {error}"))?;
            if !is_blob_hex(&blob.blob) {
                return Err("the reference names no blob".to_owned());
            }
            let media_type = blob.media_type.as_deref().unwrap_or_default();
            let extension = extension_of(media_type)
                .ok_or_else(|| format!("unknown media type '{media_type}'"))?;
            *value = json!({
                "kind": "local",
                "path": format!("{}/user/{}.{extension}", game_id.hyphenated(), blob.blob),
                "sizeBytes": blob.size_bytes,
            });
            Ok(())
        }
        Value::Object(map) => {
            if map.get("kind").and_then(Value::as_str) == Some("local") {
                return Err("a local file can't travel without its blob".to_owned());
            }
            map.values_mut()
                .try_for_each(|item| media_from_refs(game_id, item))
        }
        Value::Array(items) => items
            .iter_mut()
            .try_for_each(|item| media_from_refs(game_id, item)),
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "media_ref_tests.rs"]
mod tests;
