//! Verifying a zip with the unpack path `install_extension` uses.

use std::fs::File;
use std::io::Read;

use lapis_domain::ExtensionManifest;
use lapis_extensions::{MANIFEST_NAME, check_archive, publisher_fingerprint};

use crate::args::{Platform, VerifyRequest};
use crate::{PackError, Result};

const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;

/// What a passing zip is.
#[derive(Debug)]
pub struct Verified {
    pub id: String,
    pub version: String,
    pub platform: Platform,
    pub publisher_key: String,
    pub fingerprint: String,
}

/// Checks the zip like an install does, and that it is signed, and by `publisher_key` when
/// that is given. `--platform` may be left out only when the package lists exactly one.
pub fn verify(request: &VerifyRequest) -> Result<Verified> {
    let open = || File::open(&request.zip).map_err(PackError::io(&request.zip));
    let platform = match request.platform {
        Some(platform) => platform,
        None => only_platform(&read_manifest(open()?)?)?,
    };

    let scratch = tempfile::tempdir().map_err(|e| PackError::Verify(e.to_string()))?;
    let manifest = check_archive(open()?, scratch.path(), platform.os())?;

    let (Some(key), Some(_)) = (&manifest.publisher_key, &manifest.signature) else {
        return Err(PackError::Verify("the package is not signed".into()));
    };
    if let Some(expected) = &request.publisher_key
        && expected != key
    {
        return Err(PackError::Verify(
            "the package is signed by another publisher key than the one expected".into(),
        ));
    }
    let fingerprint = publisher_fingerprint(key)
        .ok_or_else(|| PackError::Verify("the publisher key is not valid".into()))?;
    Ok(Verified {
        id: manifest.id,
        version: manifest.version,
        platform,
        publisher_key: key.clone(),
        fingerprint,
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
    serde_json::from_slice(&bytes).map_err(|e| bad(e.to_string()))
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
