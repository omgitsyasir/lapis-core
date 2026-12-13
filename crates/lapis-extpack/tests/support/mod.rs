//! A staging tree, a template manifest, a fixed seed, a fake release source and a way to
//! run the real binary. Shared by every test file, so not all of it is used by each.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::AtomicBool;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, Utc};
use ed25519_dalek::SigningKey;
use lapis_extensions::{
    ExtensionError, Release, ReleaseAsset, ReleaseSource, ReleaseToken, RepoRef,
};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

pub const SEED: [u8; 32] = [42; 32];
pub const OTHER_SEED: [u8; 32] = [9; 32];
pub const ENTRY: &str = "bin/sidecar";
pub const DATA: &str = "data/sub/readme.txt";

pub fn seed_b64(seed: &[u8; 32]) -> String {
    STANDARD.encode(seed)
}

pub fn public_key(seed: &[u8; 32]) -> String {
    STANDARD.encode(SigningKey::from_bytes(seed).verifying_key().as_bytes())
}

/// An entry point and a data file in a subfolder.
pub fn staging(dir: &Path) -> PathBuf {
    let root = dir.join("staging");
    for (path, bytes) in [
        (ENTRY, &b"#!/bin/sh\necho hi\n"[..]),
        (DATA, &b"hello extension\n"[..]),
    ] {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, bytes).unwrap();
    }
    root
}

pub fn template_json(platforms: &[&str], entry: &str) -> String {
    serde_json::json!({
        "schemaVersion": 1,
        "id": "test.ext",
        "version": "0.0.1",
        "kind": "Acquisition",
        "displayName": "Test extension",
        "entryPoints": [entry],
        "platforms": platforms,
        "provides": ["acquisition:test"],
    })
    .to_string()
}

pub fn template(dir: &Path, platforms: &[&str], entry: &str) -> PathBuf {
    let path = dir.join("template.json");
    fs::write(&path, template_json(platforms, entry)).unwrap();
    path
}

/// Runs the real binary; `seed` becomes `LAPIS_SIGNING_KEY`.
pub fn run(args: &[&str], seed: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_lapis-extpack"));
    command.args(args).env_remove("LAPIS_SIGNING_KEY");
    if let Some(seed) = seed {
        command.env("LAPIS_SIGNING_KEY", seed);
    }
    command.output().unwrap()
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The text after `label ` on its line of stdout.
pub fn field(output: &Output, label: &str) -> String {
    let text = stdout(output);
    let prefix = format!("{label} ");
    let line = text.lines().find_map(|l| l.strip_prefix(&prefix));
    line.unwrap_or_else(|| panic!("no '{label}' in: {text}"))
        .to_owned()
}

/// Packs for `platform` into `out` with `seed`; the output as it came.
pub fn pack(dir: &Path, root: &Path, platforms: &[&str], platform: &str, out: &str) -> Output {
    let manifest = template(dir, platforms, ENTRY);
    pack_with(
        &manifest,
        root,
        platform,
        &dir.join(out),
        &seed_b64(&SEED),
        &[],
    )
}

pub fn pack_with(
    manifest: &Path,
    root: &Path,
    platform: &str,
    out: &Path,
    seed: &str,
    extra: &[&str],
) -> Output {
    let (m, r, o) = (path(manifest), path(root), path(out));
    let mut args = vec![
        "pack",
        "--manifest",
        &m,
        "--platform",
        platform,
        "--root",
        &r,
        "--out",
        &o,
    ];
    args.extend_from_slice(extra);
    run(&args, Some(seed))
}

pub fn path(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

pub fn zip_path(out: &Path, platform: &str) -> PathBuf {
    out.join(format!("lapis-extension-{platform}.zip"))
}

pub fn verify(zip: &Path, extra: &[&str]) -> Output {
    let z = path(zip);
    let mut args = vec!["verify", "--zip", &z];
    args.extend_from_slice(extra);
    run(&args, None)
}

/// Every entry of a zip, in order.
pub fn entries(zip: &Path) -> Vec<(String, Vec<u8>)> {
    let mut archive = ZipArchive::new(fs::File::open(zip).unwrap()).unwrap();
    (0..archive.len())
        .map(|i| {
            let mut entry = archive.by_index(i).unwrap();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            (entry.name().to_owned(), bytes)
        })
        .collect()
}

/// Writes a zip made of `entries`, as given, to `path`.
pub fn write_entries(path: &Path, entries: &[(String, Vec<u8>)]) {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(name.as_str(), SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    fs::write(path, zip.finish().unwrap().into_inner()).unwrap();
}

/// A release source with one release and one asset.
#[derive(Debug)]
pub struct OneZip {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl OneZip {
    fn release(&self) -> Release {
        Release {
            tag: "v1.0.0".into(),
            draft: false,
            prerelease: false,
            published_at: DateTime::<Utc>::UNIX_EPOCH,
            assets: vec![ReleaseAsset {
                name: self.name.clone(),
                size: self.bytes.len() as u64,
                api_url: "fake://asset".into(),
                browser_url: "fake://asset".into(),
            }],
        }
    }
}

impl ReleaseSource for OneZip {
    fn list(&self, _: &RepoRef, _: Option<&ReleaseToken>) -> Result<Vec<Release>, ExtensionError> {
        Ok(vec![self.release()])
    }

    fn by_tag(
        &self,
        _: &RepoRef,
        _: &str,
        _: Option<&ReleaseToken>,
    ) -> Result<Release, ExtensionError> {
        Ok(self.release())
    }

    fn download(
        &self,
        _: &ReleaseAsset,
        _: Option<&ReleaseToken>,
        writer: &mut dyn Write,
        _: &AtomicBool,
    ) -> Result<(), ExtensionError> {
        Ok(writer.write_all(&self.bytes)?)
    }
}
