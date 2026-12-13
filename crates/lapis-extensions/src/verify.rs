//! Whether a package is what its publisher signed and the player allowed. Only reads files;
//! nothing is ever executed.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signature, VerifyingKey};
use lapis_domain::{ApprovalState, ExtensionApproval, ExtensionManifest, TrustedPublisher};

use crate::canonical::canonical_bytes;
use crate::load::MANIFEST_NAME;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Verification {
    Trusted,
    /// Sound and signed by a trusted publisher; the player hasn't approved this build.
    Needed(String),
    /// The player approved another build of this version.
    Changed(String),
    Refused(String),
}

impl Verification {
    /// Why the package can't be used, if it can't.
    pub fn problem(&self) -> Option<&str> {
        match self {
            Self::Trusted => None,
            Self::Needed(reason) | Self::Changed(reason) | Self::Refused(reason) => Some(reason),
        }
    }

    pub fn state(&self, executable: bool) -> ApprovalState {
        match self {
            Self::Trusted if executable => ApprovalState::Approved,
            Self::Trusted => ApprovalState::NotRequired,
            Self::Needed(_) => ApprovalState::Needed,
            Self::Changed(_) => ApprovalState::Changed,
            Self::Refused(_) => ApprovalState::Refused,
        }
    }
}

/// What a good signature covers.
#[derive(Debug)]
pub(crate) struct Signed {
    /// BLAKE3 hex of the signed bytes.
    pub digest: String,
    pub publisher_key: String,
}

pub(crate) fn verify(
    folder: &Path,
    manifest: &ExtensionManifest,
    publishers: &[TrustedPublisher],
    approval: Option<&ExtensionApproval>,
) -> Verification {
    if let Err(reason) = check_files(folder, manifest) {
        return Verification::Refused(reason);
    }
    if !manifest.is_executable() {
        return Verification::Trusted;
    }
    let signed = match check_signature(manifest, publishers) {
        Ok(signed) => signed,
        Err(reason) => return Verification::Refused(reason),
    };

    match approval {
        None => Verification::Needed("this version has not been approved".into()),
        Some(approval)
            if approval.digest != signed.digest
                || approval.publisher_key != signed.publisher_key =>
        {
            Verification::Changed("it changed since it was approved".into())
        }
        Some(_) => Verification::Trusted,
    }
}

/// The folder holds exactly the listed files, with the listed sizes and hashes.
pub(crate) fn check_files(folder: &Path, manifest: &ExtensionManifest) -> Result<(), String> {
    let mut unlisted = list_files(folder)?;
    unlisted.remove(MANIFEST_NAME);

    for file in &manifest.files {
        let Some(path) = unlisted.remove(&file.path) else {
            return Err(format!("'{}' is missing", file.path));
        };
        let (size, hash) = lapis_fs::hash_file(&path).map_err(|e| e.to_string())?;
        if size != file.size {
            return Err(format!("'{}' has the wrong size", file.path));
        }
        if !hash.eq_ignore_ascii_case(&file.blake3) {
            return Err(format!("'{}' has been changed", file.path));
        }
    }

    match unlisted.keys().min() {
        Some(extra) => Err(format!("'{extra}' is not listed in the manifest")),
        None => Ok(()),
    }
}

/// Every file below `folder`, by its `/`-separated relative path.
fn list_files(folder: &Path) -> Result<HashMap<String, PathBuf>, String> {
    let mut files = HashMap::new();
    let mut pending = vec![(folder.to_path_buf(), String::new())];

    while let Some((dir, prefix)) = pending.pop() {
        let unreadable = |e| format!("can't read {}: {e}", dir.display());
        for entry in fs::read_dir(&dir).map_err(unreadable)? {
            let entry = entry.map_err(unreadable)?;
            let Ok(name) = entry.file_name().into_string() else {
                return Err("a file name is not UTF-8".into());
            };
            let relative = format!("{prefix}{name}");
            let kind = entry.file_type().map_err(unreadable)?;
            if kind.is_dir() {
                pending.push((entry.path(), format!("{relative}/")));
            } else if kind.is_file() {
                files.insert(relative, entry.path());
            } else {
                return Err(format!("'{relative}' is a link or special file"));
            }
        }
    }
    Ok(files)
}

/// The signature is good and its publisher trusted.
pub(crate) fn check_signature(
    manifest: &ExtensionManifest,
    publishers: &[TrustedPublisher],
) -> Result<Signed, String> {
    let signed = check_signed(manifest)?;
    if !publishers.iter().any(|p| p.key == signed.publisher_key) {
        return Err("the publisher is not trusted".into());
    }
    Ok(signed)
}

/// The signature is good, whoever made it.
pub(crate) fn check_signed(manifest: &ExtensionManifest) -> Result<Signed, String> {
    let (Some(key), Some(signature)) = (&manifest.publisher_key, &manifest.signature) else {
        return Err("it can run code but is not signed".into());
    };
    let verifying_key = parse_key(key).ok_or("the publisher key is not valid")?;
    let signature = STANDARD
        .decode(signature)
        .ok()
        .and_then(|bytes| Signature::from_slice(&bytes).ok())
        .ok_or("the signature is not valid")?;

    let bytes = canonical_bytes(manifest);
    verifying_key
        .verify_strict(&bytes, &signature)
        .map_err(|_| "the signature does not match")?;

    Ok(Signed {
        digest: lapis_fs::hash_bytes(&bytes),
        publisher_key: key.clone(),
    })
}

/// Base64 of a 32-byte ed25519 public key. Only the canonical spelling decodes.
pub(crate) fn parse_key(key: &str) -> Option<VerifyingKey> {
    let bytes: [u8; 32] = STANDARD.decode(key).ok()?.try_into().ok()?;
    VerifyingKey::from_bytes(&bytes).ok()
}
