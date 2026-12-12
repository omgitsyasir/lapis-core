//! Building signed and unsigned packages in temporary folders, and a sidecar that only
//! exists in memory.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, TimeZone, Utc};
use ed25519_dalek::{Signer, SigningKey};
use lapis_domain::{
    ExtensionFile, ExtensionKind, ExtensionManifest, InstalledExtension, Os, OverlayRules,
    Permission, ReplaceRule, TrustedPublisher,
};
use lapis_store::Store;
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, Lines, duplex};
use tokio::sync::watch;

use crate::{
    ExitFuture, ExtensionManager, MANIFEST_NAME, SidecarPipes, SidecarProcess, SidecarRunner,
    SpawnError, SpawnSpec, canonical_bytes,
};

pub(crate) const PRESET_FILES: &[(&str, &[u8])] = &[("data/saves.json", b"{}")];
pub(crate) const PACK_FILES: &[(&str, &[u8])] = &[("files/steam_api64.dll", b"emulator")];

pub(crate) fn at(second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, second).unwrap()
}

fn signing_key() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

pub(crate) fn publisher() -> TrustedPublisher {
    TrustedPublisher {
        key: STANDARD.encode(signing_key().verifying_key().as_bytes()),
        name: "Tester".into(),
        added_at: at(0),
    }
}

/// A manifest for the given files; their sizes and hashes are filled in.
pub(crate) fn manifest(
    id: &str,
    kind: ExtensionKind,
    files: &[(&str, &[u8])],
) -> ExtensionManifest {
    ExtensionManifest {
        schema_version: 1,
        id: id.into(),
        version: "1.0.0".into(),
        kind,
        display_name: id.into(),
        files: files
            .iter()
            .map(|(path, bytes)| ExtensionFile {
                path: (*path).into(),
                size: bytes.len() as u64,
                blake3: lapis_fs::hash_bytes(bytes),
            })
            .collect(),
        entry_points: Vec::new(),
        platforms: Vec::new(),
        publisher_key: None,
        signature: None,
        provides: Vec::new(),
        permissions: Vec::new(),
        overlay: None,
    }
}

pub(crate) fn sign(manifest: &mut ExtensionManifest) {
    manifest.publisher_key = Some(publisher().key);
    let signature = signing_key().sign(&canonical_bytes(manifest));
    manifest.signature = Some(STANDARD.encode(signature.to_bytes()));
}

pub(crate) fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// Writes the package under `root` and returns its version folder.
pub(crate) fn install(
    root: &Path,
    manifest: &ExtensionManifest,
    files: &[(&str, &[u8])],
) -> PathBuf {
    let folder = root.join(&manifest.id).join(&manifest.version);
    for (path, bytes) in files {
        write(&folder.join(path), bytes);
    }
    write(
        &folder.join(MANIFEST_NAME),
        &serde_json::to_vec_pretty(manifest).unwrap(),
    );
    folder
}

/// A data-only package.
pub(crate) fn preset(id: &str) -> ExtensionManifest {
    let mut preset = manifest(id, ExtensionKind::Preset, PRESET_FILES);
    preset.provides = vec![format!("preset:{}", id.to_lowercase())];
    preset
}

/// A signed (so executable) overlay pack replacing `steam_api64.dll`.
pub(crate) fn pack(id: &str, version: &str) -> ExtensionManifest {
    let mut pack = manifest(id, ExtensionKind::Overlay, PACK_FILES);
    pack.version = version.into();
    pack.provides = vec!["overlay:steam".into()];
    pack.permissions = vec![Permission::GameFiles];
    pack.overlay = Some(OverlayRules {
        replace: vec![ReplaceRule {
            target: "steam_api64.dll".into(),
            source: "files/steam_api64.dll".into(),
        }],
        add: Vec::new(),
    });
    sign(&mut pack);
    pack
}

pub(crate) struct Fixture {
    pub dir: TempDir,
    pub root: PathBuf,
    pub manager: Arc<ExtensionManager>,
}

impl Fixture {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("extensions");
        let store = Arc::new(Store::open_in_memory().unwrap());
        let manager = Arc::new(ExtensionManager::new(
            store,
            vec![root.clone()],
            Os::Windows,
        ));
        Self { dir, root, manager }
    }

    pub fn reload(&self) {
        self.manager.reload(at(1)).unwrap();
    }

    pub fn record(&self, id: &str) -> InstalledExtension {
        self.manager.record(id).unwrap()
    }

    /// The recorded reasons against `id`.
    pub fn reasons(&self, id: &str) -> String {
        self.manager
            .errors()
            .unwrap()
            .into_iter()
            .filter(|e| e.extension_id.as_deref() == Some(id))
            .map(|e| e.message)
            .collect()
    }

    /// Trusts the publisher, approves and enables `id@version` after a reload.
    pub fn enable(&self, id: &str, version: &str) {
        self.manager.trust_publisher(&publisher()).unwrap();
        self.manager.approve(id, version, at(2)).unwrap();
        self.manager.set_enabled(id, true).unwrap();
    }
}

#[derive(Debug)]
pub(crate) struct FakeProcess {
    pipes: Option<SidecarPipes>,
    exit: watch::Sender<bool>,
    killed: Arc<AtomicBool>,
    dropped: Arc<AtomicBool>,
}

/// The sidecar's ends of a [`FakeProcess`].
pub(crate) struct Remote {
    pub stdin: Lines<BufReader<DuplexStream>>,
    pub stdout: DuplexStream,
    pub stderr: DuplexStream,
    pub exit: watch::Sender<bool>,
    pub killed: Arc<AtomicBool>,
    pub dropped: Arc<AtomicBool>,
}

impl Remote {
    /// The next line the host wrote; `None` once it has closed stdin.
    pub async fn read(&mut self) -> Option<serde_json::Value> {
        let line = self.stdin.next_line().await.unwrap()?;
        Some(serde_json::from_str(&line).unwrap())
    }

    pub async fn send(&mut self, line: &str) {
        let line = format!("{line}\n");
        self.stdout.write_all(line.as_bytes()).await.unwrap();
    }

    pub fn was_killed(&self) -> bool {
        self.killed.load(Ordering::SeqCst)
    }
}

pub(crate) fn fake_sidecar() -> (FakeProcess, Remote) {
    let (stdin, their_stdin) = duplex(64 * 1024);
    let (their_stdout, stdout) = duplex(64 * 1024);
    let (their_stderr, stderr) = duplex(64 * 1024);
    let exit = watch::Sender::new(false);
    let killed = Arc::new(AtomicBool::new(false));
    let dropped = Arc::new(AtomicBool::new(false));
    let process = FakeProcess {
        pipes: Some(SidecarPipes {
            stdin: Box::new(stdin),
            stdout: Box::new(stdout),
            stderr: Box::new(stderr),
        }),
        exit: exit.clone(),
        killed: Arc::clone(&killed),
        dropped: Arc::clone(&dropped),
    };
    let remote = Remote {
        stdin: BufReader::new(their_stdin).lines(),
        stdout: their_stdout,
        stderr: their_stderr,
        exit,
        killed,
        dropped,
    };
    (process, remote)
}

impl SidecarProcess for FakeProcess {
    fn take_pipes(&mut self) -> Option<SidecarPipes> {
        self.pipes.take()
    }

    fn wait(&mut self) -> ExitFuture<'_> {
        let mut exited = self.exit.subscribe();
        Box::pin(async move {
            exited
                .wait_for(|e| *e)
                .await
                .map_err(std::io::Error::other)?;
            Ok(ExitStatus::default())
        })
    }

    fn kill_tree(&mut self) -> std::io::Result<()> {
        self.killed.store(true, Ordering::SeqCst);
        self.exit.send_replace(true);
        Ok(())
    }

    fn wait_tree(&mut self) -> ExitFuture<'_> {
        Box::pin(async { Ok(ExitStatus::default()) })
    }
}

impl Drop for FakeProcess {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

/// Counts spawns; each sidecar it starts delivers nothing and succeeds.
#[derive(Debug, Default)]
pub(crate) struct CountingRunner(pub Mutex<Vec<SpawnSpec>>);

impl CountingRunner {
    pub fn spawns(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}

impl SidecarRunner for CountingRunner {
    fn spawn(&self, spec: SpawnSpec) -> Result<Box<dyn SidecarProcess>, SpawnError> {
        self.0.lock().unwrap().push(spec);
        let (process, mut remote) = fake_sidecar();
        tokio::spawn(async move {
            remote.read().await;
            remote
                .send(r#"{"jsonrpc":"2.0","id":1,"result":{"content":{}}}"#)
                .await;
        });
        Ok(Box::new(process))
    }
}
