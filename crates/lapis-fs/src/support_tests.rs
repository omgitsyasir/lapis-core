use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use chrono::DateTime;
use lapis_domain::ProtectionInfo;

use crate::{OverlayFile, OverlayRequest, OverlaySource};

pub(crate) fn put(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

pub(crate) fn get(root: &Path, relative: &str) -> Vec<u8> {
    fs::read(root.join(relative)).unwrap()
}

/// Every file and its bytes, and every folder outside `.lapis-vanilla/`.
pub(crate) fn contents(root: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    let mut all = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(root).unwrap().to_string_lossy();
            let relative = relative.replace('\\', "/");
            if path.is_dir() {
                if !relative.starts_with(".lapis-vanilla") {
                    all.insert(relative, None);
                }
                pending.push(path);
            } else {
                all.insert(relative, Some(fs::read(path).unwrap()));
            }
        }
    }
    all
}

pub(crate) fn request(provider: &str, files: &[(&str, &[u8])]) -> OverlayRequest {
    OverlayRequest {
        provider: provider.to_owned(),
        version: Some("1".to_owned()),
        files: files
            .iter()
            .map(|(path, bytes)| OverlayFile {
                path: (*path).to_owned(),
                source: OverlaySource::Bytes(bytes.to_vec()),
            })
            .collect(),
        protection: ProtectionInfo::default(),
        confirmed: false,
        applied_at: DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
    }
}

/// A minimal PE whose section table starts past the first 4 KiB.
pub(crate) fn pe(section: &str) -> Vec<u8> {
    let header = 5000usize;
    let mut bytes = vec![0u8; header + 24 + 40];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[60..64].copy_from_slice(&(header as u32).to_le_bytes());
    bytes[header..header + 4].copy_from_slice(b"PE\0\0");
    bytes[header + 6] = 1;
    bytes[header + 24..header + 24 + section.len()].copy_from_slice(section.as_bytes());
    bytes
}
