//! A signed acquisition package and a sidecar that only exists in memory.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signer, SigningKey};
use lapis_domain::{ExtensionFile, ExtensionKind, ExtensionManifest};
use lapis_extensions::{
    ExitFuture, MANIFEST_NAME, SidecarPipes, SidecarProcess, SidecarRunner, SpawnError, SpawnSpec,
    canonical_bytes,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, duplex};
use tokio::sync::watch;

use crate::test_support::Bed;

pub(crate) const ID: &str = "Depot";
pub(crate) const VERSION: &str = "1.0.0";
const PROGRAM: (&str, &[u8]) = ("bin/tool.exe", b"program");

fn signing_key() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

pub(crate) fn publisher_key() -> String {
    STANDARD.encode(signing_key().verifying_key().as_bytes())
}

/// Puts a signed package serving driver key `depot` in the default extension folder.
pub(crate) fn install_depot(bed: &Bed) {
    let (path, bytes) = PROGRAM;
    let mut manifest = ExtensionManifest {
        schema_version: 1,
        id: ID.into(),
        version: VERSION.into(),
        kind: ExtensionKind::Acquisition,
        display_name: ID.into(),
        files: vec![ExtensionFile {
            path: path.into(),
            size: bytes.len() as u64,
            blake3: blake3::hash(bytes).to_hex().to_string(),
        }],
        entry_points: vec![path.into()],
        platforms: Vec::new(),
        publisher_key: Some(publisher_key()),
        signature: None,
        provides: vec!["acquisition:depot".into()],
        permissions: Vec::new(),
        overlay: None,
    };
    let signature = signing_key().sign(&canonical_bytes(&manifest));
    manifest.signature = Some(STANDARD.encode(signature.to_bytes()));

    let folder = bed.path(&format!("data/extensions/{ID}/{VERSION}"));
    fs::create_dir_all(folder.join("bin")).unwrap();
    fs::write(folder.join(path), bytes).unwrap();
    let json = serde_json::to_vec(&manifest).unwrap();
    fs::write(folder.join(MANIFEST_NAME), json).unwrap();
}

/// Each sidecar reads its request, then delivers `game.exe`, or says nothing if `hangs`.
#[derive(Debug, Default)]
pub(crate) struct FakeSidecars {
    pub hangs: bool,
    pub spawns: AtomicUsize,
    /// Requests read.
    pub requests: Arc<AtomicUsize>,
    pub killed: Arc<AtomicBool>,
}

impl SidecarRunner for FakeSidecars {
    fn spawn(&self, _spec: SpawnSpec) -> Result<Box<dyn SidecarProcess>, SpawnError> {
        self.spawns.fetch_add(1, Ordering::SeqCst);
        let (stdin, their_stdin) = duplex(64 * 1024);
        let (mut their_stdout, stdout) = duplex(64 * 1024);
        let (their_stderr, stderr) = duplex(64 * 1024);
        let exit = watch::Sender::new(false);
        let process = FakeSidecar {
            pipes: Some(SidecarPipes {
                stdin: Box::new(stdin),
                stdout: Box::new(stdout),
                stderr: Box::new(stderr),
            }),
            exit: exit.clone(),
            killed: Arc::clone(&self.killed),
        };

        let (hangs, requests) = (self.hangs, Arc::clone(&self.requests));
        tokio::spawn(async move {
            let _stderr = their_stderr;
            let mut lines = BufReader::new(their_stdin).lines();
            let line = lines.next_line().await.unwrap().unwrap();
            requests.fetch_add(1, Ordering::SeqCst);
            if hangs {
                // Holding the pipes open keeps the conversation alive until it is killed.
                exit.subscribe().wait_for(|e| *e).await.unwrap();
                return;
            }
            let request: serde_json::Value = serde_json::from_str(&line).unwrap();
            let staging = PathBuf::from(request["params"]["stagingDir"].as_str().unwrap());
            fs::write(staging.join("game.exe"), "MZ").unwrap();
            let response = concat!(
                r#"{"jsonrpc":"2.0","id":1,"result":{"content":{"actions":"#,
                r#"[{"name":"Play","executable":"game.exe","isPrimary":true}]}}}"#,
                "\n"
            );
            their_stdout.write_all(response.as_bytes()).await.unwrap();
            exit.send_replace(true);
        });
        Ok(Box::new(process))
    }
}

#[derive(Debug)]
struct FakeSidecar {
    pipes: Option<SidecarPipes>,
    exit: watch::Sender<bool>,
    killed: Arc<AtomicBool>,
}

impl SidecarProcess for FakeSidecar {
    fn take_pipes(&mut self) -> Option<SidecarPipes> {
        self.pipes.take()
    }

    fn wait(&mut self) -> ExitFuture<'_> {
        let mut exited = self.exit.subscribe();
        Box::pin(async move {
            exited.wait_for(|e| *e).await.map_err(io::Error::other)?;
            Ok(ExitStatus::default())
        })
    }

    fn kill_tree(&mut self) -> io::Result<()> {
        self.killed.store(true, Ordering::SeqCst);
        self.exit.send_replace(true);
        Ok(())
    }

    fn wait_tree(&mut self) -> ExitFuture<'_> {
        Box::pin(async { Ok(ExitStatus::default()) })
    }
}
