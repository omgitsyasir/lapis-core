//! Packing: staging tree + template manifest + signing seed -> signed zip, checked again
//! before it is put in place.

use std::fs;
use std::io::Read;
use std::path::PathBuf;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::Signer;
use lapis_domain::{ExtensionFile, ExtensionManifest};
use lapis_extensions::canonical_bytes;
use sha2::{Digest, Sha256};

use crate::args::{PackRequest, VerifyRequest};
use crate::tree::{StagedFile, walk};
use crate::{PackError, Result, archive, check, key};

/// What a finished pack produced.
#[derive(Debug)]
pub struct Packed {
    pub zip: PathBuf,
    pub sha256: String,
    pub blake3: String,
    pub public_key: String,
    pub fingerprint: String,
}

pub fn pack(request: &PackRequest) -> Result<Packed> {
    let signing = key::load_signing_key()?;
    let public_key = key::public_key(&signing);
    let fingerprint = key::fingerprint(&public_key)?;

    let template = fs::read(&request.manifest).map_err(PackError::io(&request.manifest))?;
    let mut manifest: ExtensionManifest = serde_json::from_slice(&template)
        .map_err(|e| PackError::Manifest(format!("{}: {e}", request.manifest.display())))?;
    refuse_out_in_root(&request.root, &request.out)?;
    let files = walk(&request.root)?;

    if let Some(version) = &request.version {
        semver::Version::parse(version)
            .map_err(|e| PackError::Manifest(format!("--version is not a semver version: {e}")))?;
        manifest.version.clone_from(version);
    }
    let platform = request.platform.name();
    if !manifest.platforms.is_empty()
        && !manifest
            .platforms
            .iter()
            .any(|p| p.eq_ignore_ascii_case(platform))
    {
        return Err(PackError::Manifest(format!(
            "the template does not list the platform {platform}"
        )));
    }
    manifest.platforms = vec![platform.to_owned()];
    manifest.files = listed(&files);
    for entry in &manifest.entry_points {
        if !manifest.files.iter().any(|f| &f.path == entry) {
            return Err(PackError::Manifest(format!(
                "entry point '{}' is not in the staging tree",
                entry.escape_default()
            )));
        }
    }

    manifest.publisher_key = Some(public_key.clone());
    manifest.signature = None;
    let signature = signing.sign(&canonical_bytes(&manifest));
    manifest.signature = Some(STANDARD.encode(signature.to_bytes()));
    manifest
        .validate()
        .map_err(|e| PackError::Manifest(e.to_string()))?;

    let mut bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|e| PackError::Manifest(e.to_string()))?;
    bytes.push(b'\n');

    fs::create_dir_all(&request.out).map_err(PackError::io(&request.out))?;
    let target = request.out.join(format!("lapis-extension-{platform}.zip"));
    let temp =
        tempfile::NamedTempFile::new_in(&request.out).map_err(PackError::io(&request.out))?;
    archive::write_zip(temp.as_file(), &bytes, &files, &manifest.entry_points)?;

    let check = VerifyRequest {
        zip: temp.path().to_path_buf(),
        platform: Some(request.platform),
        publisher_key: Some(public_key.clone()),
    };
    check::verify(&check)?;
    let sha256 = sha256_of(temp.path())?;
    let (_, blake3) =
        lapis_fs::hash_file(temp.path()).map_err(|e| PackError::Verify(e.to_string()))?;
    set_readable(temp.as_file())?;
    temp.persist(&target)
        .map_err(|e| PackError::io(&target)(e.error))?;

    Ok(Packed {
        zip: target,
        sha256,
        blake3,
        public_key,
        fingerprint,
    })
}

fn listed(files: &[StagedFile]) -> Vec<ExtensionFile> {
    files
        .iter()
        .map(|f| ExtensionFile {
            path: f.path.clone(),
            size: f.size,
            blake3: f.blake3.clone(),
        })
        .collect()
}

fn sha256_of(path: &std::path::Path) -> Result<String> {
    let mut file = fs::File::open(path).map_err(PackError::io(path))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(PackError::io(path))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// A zip written below the staging root would be packed into the next run.
fn refuse_out_in_root(root: &std::path::Path, out: &std::path::Path) -> Result<()> {
    let root = fs::canonicalize(root).map_err(PackError::io(root))?;
    let absolute = std::path::absolute(out).map_err(PackError::io(out))?;
    let mut rest = Vec::new();
    let mut base = absolute.as_path();
    let resolved = loop {
        if let Ok(real) = fs::canonicalize(base) {
            break real;
        }
        match (base.parent(), base.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                base = parent;
            }
            _ => break absolute.clone(),
        }
    };
    let resolved = rest.iter().rev().fold(resolved, |acc, part| acc.join(part));
    if resolved.starts_with(&root) {
        return Err(PackError::Tree(
            "--out must not be inside --root".to_owned(),
        ));
    }
    Ok(())
}

/// Temp files are created 0600; the release zip is public.
#[cfg(unix)]
fn set_readable(file: &fs::File) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(fs::Permissions::from_mode(0o644))
        .map_err(PackError::io(std::path::Path::new("zip")))
}

#[cfg(not(unix))]
fn set_readable(_file: &fs::File) -> Result<()> {
    Ok(())
}
