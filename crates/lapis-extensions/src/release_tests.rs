//! Also the fake source and the archives the install and update tests are made of.

use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use lapis_domain::ExtensionManifest;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::*;
use crate::MANIFEST_NAME;
use crate::test_support::at;

pub(crate) const WINDOWS_ASSET: &str = "lapis-extension-windows.zip";

pub(crate) fn zip_with(
    entries: &[(&str, &[u8])],
    extra: impl FnOnce(&mut ZipWriter<Cursor<Vec<u8>>>),
) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    extra(&mut zip);
    zip.finish().unwrap().into_inner()
}

/// A release asset holding `manifest` and `files`.
pub(crate) fn package(manifest: &ExtensionManifest, files: &[(&str, &[u8])]) -> Vec<u8> {
    let manifest = serde_json::to_vec(manifest).unwrap();
    let mut entries = vec![(MANIFEST_NAME, manifest.as_slice())];
    entries.extend_from_slice(files);
    zip_with(&entries, |_| {})
}

/// Releases held in memory.
#[derive(Debug, Default)]
pub(crate) struct FakeSource {
    releases: Mutex<HashMap<String, Vec<Release>>>,
    assets: Mutex<HashMap<String, Vec<u8>>>,
    pub lists: AtomicUsize,
}

impl FakeSource {
    /// Adds a release to `repo`, published at the second given.
    pub fn publish(&self, repo: &str, tag: &str, second: u32, assets: &[(&str, Vec<u8>)]) {
        let assets = assets
            .iter()
            .map(|(name, bytes)| {
                let url = format!("{repo}/{tag}/{name}");
                self.assets
                    .lock()
                    .unwrap()
                    .insert(url.clone(), bytes.clone());
                ReleaseAsset {
                    name: (*name).into(),
                    size: bytes.len() as u64,
                    api_url: url.clone(),
                    browser_url: url,
                }
            })
            .collect();
        let release = Release {
            tag: tag.into(),
            draft: false,
            prerelease: false,
            published_at: at(second),
            assets,
        };
        self.releases
            .lock()
            .unwrap()
            .entry(repo.into())
            .or_default()
            .push(release);
    }
}

impl ReleaseSource for FakeSource {
    fn list(&self, repo: &RepoRef, _: Option<&ReleaseToken>) -> Result<Vec<Release>> {
        self.lists.fetch_add(1, Ordering::SeqCst);
        let releases = self.releases.lock().unwrap();
        releases
            .get(&repo.to_string())
            .cloned()
            .ok_or(ExtensionError::ReleaseNotFound)
    }

    fn by_tag(&self, repo: &RepoRef, tag: &str, token: Option<&ReleaseToken>) -> Result<Release> {
        self.list(repo, token)?
            .into_iter()
            .find(|r| r.tag == tag)
            .ok_or(ExtensionError::ReleaseNotFound)
    }

    fn download(
        &self,
        asset: &ReleaseAsset,
        _: Option<&ReleaseToken>,
        writer: &mut dyn Write,
        _: &AtomicBool,
    ) -> Result<()> {
        let bytes = self.assets.lock().unwrap().get(&asset.api_url).cloned();
        Ok(writer.write_all(&bytes.ok_or(ExtensionError::ReleaseNotFound)?)?)
    }
}

#[test]
fn only_owner_and_repo_is_a_repository() {
    assert_eq!(
        RepoRef::parse("Some-One/re.po_2").unwrap().to_string(),
        "Some-One/re.po_2"
    );
    let long = format!("{}/r", "a".repeat(40));
    for bad in [
        "repo",
        "a/b/c",
        "https://github.com/a/b",
        "a/..",
        "a/.",
        "a_b/c",
        "/b",
        "a/",
        "a/b?x",
        long.as_str(),
    ] {
        assert!(
            matches!(RepoRef::parse(bad), Err(ExtensionError::InvalidRepo)),
            "{bad}"
        );
    }
}

#[test]
fn a_token_is_never_shown() {
    let token = ReleaseToken::parse(Some("ghp_secret".into())).unwrap();
    assert!(!format!("{token:?}").contains("secret"));
    assert!(ReleaseToken::parse(Some(String::new())).unwrap().is_none());
    assert!(ReleaseToken::parse(None).unwrap().is_none());
    for bad in ["ghp_sec ret", "ghp_secret\n", "ghp_sécret"] {
        let error = ReleaseToken::parse(Some(bad.into())).unwrap_err();
        assert!(!format!("{error} {error:?}").contains("ghp_"), "{error}");
    }
}
