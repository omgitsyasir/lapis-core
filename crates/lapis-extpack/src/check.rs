//! Verifying a zip with the unpack path `install_extension` uses.

use std::fs::File;
use std::io::Read;

use lapis_domain::{CoreError, ExtensionManifest};
use lapis_extensions::{MANIFEST_NAME, check_archive};

use crate::args::{Platform, VerifyRequest};
use crate::{PackError, Result};

const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;

/// What a passing zip is.
#[derive(Debug)]
pub struct Verified {
    pub id: String,
    pub version: String,
    pub platform: Platform,
}

/// Checks the zip like an install does: layout, the exact file list, sizes and hashes.
/// `--platform` may be left out only when the package lists exactly one.
pub fn verify(request: &VerifyRequest) -> Result<Verified> {
    let open = || File::open(&request.zip).map_err(PackError::io(&request.zip));
    let platform = match request.platform {
        Some(platform) => platform,
        None => only_platform(&read_manifest(open()?)?)?,
    };

    let scratch = tempfile::tempdir().map_err(|e| PackError::Verify(e.to_string()))?;
    let manifest = check_archive(open()?, scratch.path(), platform.os())?;
    Ok(Verified {
        id: manifest.id,
        version: manifest.version,
        platform,
    })
}

/// The manifest at the zip's root, read without any check beyond its shape.
pub fn read_manifest(file: File) -> Result<ExtensionManifest> {
    let bad = |e: String| PackError::Verify(format!("no readable {MANIFEST_NAME}: {e}"));
    let mut archive = zip::ZipArchive::new(file).map_err(|e| bad(e.to_string()))?;
    let entry = archive
        .by_name(MANIFEST_NAME)
        .map_err(|e| bad(e.to_string()))?;
    let mut bytes = Vec::new();
    entry
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| bad(e.to_string()))?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(bad("it is larger than 4 MiB".into()));
    }
    ExtensionManifest::from_json(&bytes).map_err(|e| match e {
        // A kind only schema version 1 had, said as it is.
        CoreError::UnsupportedKind(_) => PackError::Verify(e.to_string()),
        CoreError::InvalidManifest(reason) => bad(reason),
        other => bad(other.to_string()),
    })
}

fn only_platform(manifest: &ExtensionManifest) -> Result<Platform> {
    match manifest.platforms.as_slice() {
        [one] => Platform::from_listed(one).ok_or_else(|| {
            PackError::Verify(format!("unknown platform '{}'", one.escape_default()))
        }),
        _ => Err(PackError::usage(
            "--platform is required unless the package lists exactly one platform",
        )),
    }
}
