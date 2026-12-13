//! The publisher's signing key: made once, then read from the environment to sign. The seed
//! is never printed, logged or put in an error.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::SigningKey;
use lapis_extensions::publisher_fingerprint;

use crate::args::FingerprintSource;
use crate::{PackError, Result};

/// The environment variable that holds the base64 seed.
pub const SEED_VARIABLE: &str = "LAPIS_SIGNING_KEY";

/// A freshly made key's public half.
#[derive(Debug)]
pub struct Generated {
    pub public_key: String,
    pub fingerprint: String,
}

/// Writes a new random seed to `out`, which must not exist yet. On Unix the file is made
/// readable by its owner only; on Windows it gets the folder's permissions, so keep it in a
/// private folder.
pub fn generate(out: &Path) -> Result<Generated> {
    let mut seed = [0u8; 32];
    getrandom::getrandom(&mut seed)
        .map_err(|_| PackError::Key("no random numbers are available".into()))?;
    let written = write_seed(out, &seed);
    let signing = SigningKey::from_bytes(&seed);
    seed.fill(0);
    written?;
    let public_key = public_key(&signing);
    let fingerprint = fingerprint(&public_key)?;
    Ok(Generated {
        public_key,
        fingerprint,
    })
}

fn write_seed(out: &Path, seed: &[u8; 32]) -> Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(out).map_err(|e| match e.kind() {
        ErrorKind::AlreadyExists => PackError::Key(format!(
            "{} already exists; refusing to overwrite a key",
            out.display()
        )),
        _ => PackError::io(out)(e),
    })?;
    let mut text = STANDARD.encode(seed);
    text.push('\n');
    let result = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    text.clear();
    if let Err(e) = result {
        drop(file);
        let _ = fs::remove_file(out);
        return Err(PackError::io(out)(e));
    }
    Ok(())
}

/// The signing key in [`SEED_VARIABLE`]: base64 of exactly 32 bytes.
pub fn load_signing_key() -> Result<SigningKey> {
    let invalid = || {
        PackError::Key(format!(
            "{SEED_VARIABLE} must hold the base64 of a 32-byte seed"
        ))
    };
    let mut text = std::env::var(SEED_VARIABLE).map_err(|e| match e {
        std::env::VarError::NotPresent => PackError::Key(format!("{SEED_VARIABLE} is not set")),
        std::env::VarError::NotUnicode(_) => invalid(),
    })?;
    let decoded = STANDARD.decode(text.trim_ascii());
    text.clear();
    let mut bytes = decoded.map_err(|_| invalid())?;
    let seed: Result<[u8; 32], _> = bytes.as_slice().try_into();
    bytes.fill(0);
    let mut seed = seed.map_err(|_| invalid())?;
    let key = SigningKey::from_bytes(&seed);
    seed.fill(0);
    Ok(key)
}

/// Base64 of the public key.
pub fn public_key(key: &SigningKey) -> String {
    STANDARD.encode(key.verifying_key().as_bytes())
}

/// The fingerprint of a base64 public key.
pub fn fingerprint(public_key: &str) -> Result<String> {
    publisher_fingerprint(public_key)
        .ok_or_else(|| PackError::Key("not a base64 ed25519 public key".into()))
}

/// The fingerprint of the key given, or of the key a manifest names.
pub fn fingerprint_of(source: &FingerprintSource) -> Result<String> {
    match source {
        FingerprintSource::Key(key) => fingerprint(key.trim_ascii()),
        FingerprintSource::Manifest(path) => {
            let bytes = fs::read(path).map_err(PackError::io(path))?;
            let value: serde_json::Value = serde_json::from_slice(&bytes)
                .map_err(|e| PackError::Manifest(format!("{}: {e}", path.display())))?;
            match value.get("publisherKey").and_then(|k| k.as_str()) {
                Some(key) => fingerprint(key),
                None => Err(PackError::Manifest(format!(
                    "{} has no publisherKey",
                    path.display()
                ))),
            }
        }
    }
}
