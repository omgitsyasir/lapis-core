use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::sync::atomic::AtomicUsize;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use chrono::DateTime;
use lapis_domain::{ExtensionFile, ExtensionKind, ExtensionManifest};
use lapis_extensions::{Release, ReleaseAsset, ReleaseSource};

use super::*;
use crate::DiagnosticFilter;
use crate::test_support::{Bed, until, wait_until};

const TOKEN: &str = "ghp_neverkeepme";
const ASSET: &str = "lapis-extension-windows.zip";

/// A `Remote` package of `data@version`: listed, never run.
fn package(version: &str) -> Vec<u8> {
    let manifest = serde_json::to_vec(&manifest(version)).unwrap();
    zip(&[("lapis-extension.json", &manifest), ("data.json", b"{}")])
}

/// The manifest of [`package`], which lists `data.json` holding `{}`.
fn manifest(version: &str) -> ExtensionManifest {
    let data = b"{}";
    ExtensionManifest {
        schema_version: 2,
        id: "data".into(),
        version: version.into(),
        kind: ExtensionKind::Remote,
        display_name: "Data".into(),
        files: vec![ExtensionFile {
            path: "data.json".into(),
            size: data.len() as u64,
            blake3: blake3::hash(data).to_hex().to_string(),
        }],
        entry_points: vec!["data.json".into()],
        platforms: Vec::new(),
        provides: vec!["remote:data".into()],
        permissions: Vec::new(),
        overlay: None,
        config_schema: None,
        game_settings_schema: None,
        remote: Some(lapis_domain::RemoteManifest {
            protocol: 1,
            instance_schema: serde_json::json!({"type": "object"}),
            datasets: None,
            max_instances: None,
            max_blob_bytes: None,
            encryption: Default::default(),
        }),
        service: None,
    }
}

/// `o/r` holds what was published; any other repository refuses the token.
#[derive(Debug, Default)]
struct Source {
    releases: Mutex<Vec<(String, Vec<u8>)>>,
    tokens: Mutex<HashMap<String, usize>>,
    /// While true a download waits.
    held: Mutex<bool>,
    let_go: Condvar,
    downloads: AtomicUsize,
}

impl Source {
    fn publish(&self, version: &str) {
        let release = (version.to_owned(), package(version));
        self.releases.lock().unwrap().push(release);
    }

    fn hold(&self, held: bool) {
        *self.held.lock().unwrap() = held;
        self.let_go.notify_all();
    }

    fn seen(&self, token: Option<&ReleaseToken>) {
        let secret = token.map_or_else(String::new, |t| t.secret().to_owned());
        *self.tokens.lock().unwrap().entry(secret).or_default() += 1;
    }
}

impl ReleaseSource for Source {
    fn list(
        &self,
        repo: &RepoRef,
        token: Option<&ReleaseToken>,
    ) -> lapis_extensions::Result<Vec<Release>> {
        self.seen(token);
        if repo.to_string() != "o/r" {
            return Err(ExtensionError::Unauthorized);
        }
        let releases = self.releases.lock().unwrap();
        Ok(releases
            .iter()
            .enumerate()
            .map(|(index, (version, bytes))| Release {
                tag: version.clone(),
                draft: false,
                prerelease: false,
                published_at: DateTime::UNIX_EPOCH,
                assets: vec![ReleaseAsset {
                    name: ASSET.into(),
                    size: bytes.len() as u64,
                    api_url: index.to_string(),
                    browser_url: index.to_string(),
                }],
            })
            .collect())
    }

    fn by_tag(
        &self,
        repo: &RepoRef,
        tag: &str,
        token: Option<&ReleaseToken>,
    ) -> lapis_extensions::Result<Release> {
        self.list(repo, token)?
            .into_iter()
            .find(|r| r.tag == tag)
            .ok_or(ExtensionError::ReleaseNotFound)
    }

    fn download(
        &self,
        asset: &ReleaseAsset,
        token: Option<&ReleaseToken>,
        writer: &mut dyn Write,
        _: &AtomicBool,
    ) -> lapis_extensions::Result<()> {
        self.seen(token);
        self.downloads.fetch_add(1, Ordering::SeqCst);
        let held = self.held.lock().unwrap();
        drop(self.let_go.wait_while(held, |held| *held).unwrap());
        let index: usize = asset.api_url.parse().unwrap();
        let bytes = self.releases.lock().unwrap()[index].1.clone();
        Ok(writer.write_all(&bytes)?)
    }
}

async fn open(bed: &Bed, source: &Arc<Source>) -> LapisEngine {
    let mut config = bed.config();
    config.release_source = source.clone();
    LapisEngine::open(config).await.unwrap().0
}

fn private() -> UpdateOptions {
    UpdateOptions {
        github_token: Some(TOKEN.into()),
    }
}

fn install_options() -> InstallOptions {
    InstallOptions {
        github_token: Some(TOKEN.into()),
        ..Default::default()
    }
}

#[tokio::test]
async fn installs_checks_and_updates() {
    let bed = Bed::new();
    let source = Arc::new(Source::default());
    source.publish("1.0.0");
    let engine = open(&bed, &source).await;
    let mut events = engine.subscribe();

    let installed = engine
        .install_extension("o/r", Default::default())
        .await
        .unwrap();
    assert!(!installed.enabled);
    assert_eq!(installed.problem, None);
    assert_eq!(installed.source_key, "github:o/r");
    until(&mut events, |e| matches!(e, EngineEvent::ExtensionsChanged)).await;

    let none = engine.update_extension("data", Default::default()).await;
    assert_eq!(none.unwrap(), None);
    source.publish("1.1.0");
    let checked = engine
        .check_extension_updates(Default::default())
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(&checked).unwrap(),
        serde_json::json!([{
            "extensionId": "data", "installedVersion": "1.0.0", "installedTag": "1.0.0",
            "latestTag": "1.1.0", "available": true, "error": null,
        }])
    );
    let updated = engine.update_extension("data", Default::default()).await;
    assert_eq!(updated.unwrap().unwrap().version, "1.1.0");

    let repo = engine.install_extension("not a repo", Default::default());
    assert_eq!(repo.await.unwrap_err().code, "extension.invalidRepo");
    let missing = engine.update_extension("nothing", Default::default());
    assert_eq!(missing.await.unwrap_err().code, "extension.notFound");
    engine.shutdown().await;
}

#[tokio::test]
async fn a_token_reaches_the_source_and_nothing_else() {
    let bed = Bed::new();
    let source = Arc::new(Source::default());
    source.publish("1.0.0");
    let engine = open(&bed, &source).await;

    engine
        .install_extension("o/r", install_options())
        .await
        .unwrap();
    let refused = engine
        .install_extension("x/y", install_options())
        .await
        .unwrap_err();
    assert_eq!(refused.code, "extension.unauthorized");
    let spaced = InstallOptions {
        github_token: Some(format!("{TOKEN} ")),
        ..Default::default()
    };
    let spaced = engine.install_extension("o/r", spaced).await.unwrap_err();
    engine.check_extension_updates(private()).await.unwrap();
    engine.update_extension("data", private()).await.unwrap();

    assert!(source.tokens.lock().unwrap().contains_key(TOKEN));
    let log = engine.diagnostics(DiagnosticFilter::default()).await;
    let shown = format!(
        "{refused:?} {spaced:?} {log:?} {:?} {:?}",
        install_options(),
        private()
    );
    assert!(!shown.contains("neverkeepme"), "{shown}");
    for name in ["data/records.db", "data/records.db-wal"] {
        let bytes = match fs::read(bed.path(name)) {
            Err(e) if name.ends_with("-wal") && e.kind() == std::io::ErrorKind::NotFound => {
                continue;
            }
            read => read.unwrap(),
        };
        let found = bytes.windows(TOKEN.len()).any(|w| w == TOKEN.as_bytes());
        assert!(!found, "{name}");
    }
    engine.shutdown().await;
}

#[tokio::test]
async fn shutdown_does_not_wait_for_a_download() {
    let bed = Bed::new();
    let source = Arc::new(Source::default());
    source.publish("1.0.0");
    source.hold(true);
    let engine = open(&bed, &source).await;
    let installing = tokio::spawn({
        let engine = engine.clone();
        async move { engine.install_extension("o/r", Default::default()).await }
    });
    wait_until(|| source.downloads.load(Ordering::SeqCst) > 0).await;

    tokio::time::timeout(Duration::from_secs(10), engine.shutdown())
        .await
        .expect("shutdown waited");
    let error = installing.await.unwrap().unwrap_err();
    assert_eq!(error.code, "engine.shuttingDown");
    assert!(!bed.path("data/extensions/data").exists());
    assert!(bed.path("data/extensions/.incoming").exists());

    let engine = open(&bed, &source).await;
    assert!(!bed.path("data/extensions/.incoming").exists());
    assert!(engine.extensions().await.unwrap().extensions.is_empty());
    engine.shutdown().await;
    source.hold(false);
}

#[path = "installs_zip_tests.rs"]
mod zip_support;
use zip_support::zip;

#[path = "installs_file_tests.rs"]
mod file;

#[path = "installs_folder_tests.rs"]
mod folder;

#[path = "bundled_tests.rs"]
mod bundled;
