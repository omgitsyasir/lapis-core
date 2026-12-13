//! What a publisher's tooling needs from the install path: the same archive check an install
//! runs, and the short fingerprint that names a publisher key.

use std::fs::File;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use lapis_domain::{ExtensionManifest, Os};

use crate::Result;
use crate::unpack::{Staging, unpack};
use crate::verify::parse_key;

/// Runs the exact unpack an install runs on `archive`, extracting under `scratch`, and
/// returns its manifest. What was extracted is removed again, whatever the outcome.
pub fn check_archive(archive: File, scratch: &Path, os: Os) -> Result<ExtensionManifest> {
    let staging = Staging::new(scratch)?;
    let (_, manifest) = unpack(archive, &staging, os)?;
    Ok(manifest)
}

/// The fingerprint of a base64 ed25519 public key: the first 16 bytes of the BLAKE3 hash of
/// its 32 raw bytes, as 32 lowercase hex digits in 8 groups of 4 joined by `:`. `None` when
/// the key is not valid.
pub fn publisher_fingerprint(key: &str) -> Option<String> {
    parse_key(key)?;
    let raw = STANDARD.decode(key).ok()?;
    let hash = lapis_fs::hash_bytes(&raw);
    let digits = hash.get(..32)?;
    let groups: Vec<&str> = (0..8)
        .filter_map(|i| digits.get(i * 4..i * 4 + 4))
        .collect();
    Some(groups.join(":"))
}

#[cfg(test)]
#[path = "publish_tests.rs"]
mod tests;
