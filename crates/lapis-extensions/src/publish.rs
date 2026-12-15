//! What a publisher's tooling needs from the install path: the same archive check an install
//! runs.

use std::fs::File;
use std::path::Path;

use lapis_domain::{ExtensionManifest, Os};

use crate::Result;
use crate::unpack::{Staging, unpack};

/// Runs the exact unpack an install runs on `archive`, extracting under `scratch`, and
/// returns its manifest. What was extracted is removed again, whatever the outcome.
pub fn check_archive(archive: File, scratch: &Path, os: Os) -> Result<ExtensionManifest> {
    let staging = Staging::new(scratch)?;
    let (_, manifest) = unpack(archive, &staging, os)?;
    Ok(manifest)
}

#[cfg(test)]
#[path = "publish_tests.rs"]
mod tests;
