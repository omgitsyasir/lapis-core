//! A reference to a blob in an op value (`protocol/v1/lapis-sync.md` §4).

use serde::{Deserialize, Serialize};

/// Whether `text` names a blob: the BLAKE3-256 of its content as 64 lowercase hex digits.
pub fn is_blob_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `{"blob": "<hex>", "sizeBytes": n}`, with `"mediaType"` for media.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobRef {
    pub blob: String,
    pub size_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_has_the_documented_shape() {
        let hex = "a".repeat(64);
        let plain = BlobRef {
            blob: hex.clone(),
            size_bytes: 3,
            media_type: None,
        };
        let json = serde_json::to_string(&plain).unwrap();
        assert_eq!(json, format!(r#"{{"blob":"{hex}","sizeBytes":3}}"#));

        let media = BlobRef {
            media_type: Some("image/png".into()),
            ..plain
        };
        let json = serde_json::to_string(&media).unwrap();
        assert!(json.ends_with(r#""mediaType":"image/png"}"#));
        assert_eq!(serde_json::from_str::<BlobRef>(&json).unwrap(), media);
    }

    #[test]
    fn blob_names_are_lowercase_hex_of_64_digits() {
        assert!(is_blob_hex(&"0f".repeat(32)));
        assert!(!is_blob_hex(&"0F".repeat(32)));
        assert!(!is_blob_hex(&"0f".repeat(31)));
        assert!(!is_blob_hex(&format!("{}g", "0".repeat(63))));
    }
}
