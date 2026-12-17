//! A program package and a sidecar that only exists in memory.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use lapis_domain::{ExtensionFile, ExtensionKind, ExtensionManifest, RemoteManifest};
use lapis_extensions::{
    ExitFuture, MANIFEST_NAME, SidecarPipes, SidecarProcess, SidecarRunner, SpawnError, SpawnSpec,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, duplex};
use tokio::sync::watch;

use crate::test_support::Bed;

pub(crate) const ID: &str = "Depot";
pub(crate) const VERSION: &str = "1.0.0";
const PROGRAM: (&str, &[u8]) = ("bin/tool.exe", b"program");

/// Puts a package serving driver key `depot` in the default extension folder.
pub(crate) fn install_depot(bed: &Bed) {
    install_package(bed, ID, ExtensionKind::Acquisition, "acquisition:depot");
}

/// Puts a program package providing `capability` in the default extension folder.
pub(crate) fn install_package(bed: &Bed, id: &str, kind: ExtensionKind, capability: &str) {
    let (path, bytes) = PROGRAM;
    let remote = (kind == ExtensionKind::Remote).then(|| RemoteManifest {
        protocol: 1,
        instance_schema: serde_json::json!({"type": "object"}),
        datasets: None,
        max_instances: None,
        max_blob_bytes: None,
        encryption: Default::default(),
    });
    let manifest = ExtensionManifest {
        schema_version: if remote.is_some() || kind == ExtensionKind::Service {
            2
        } else {
            1
        },
        id: id.into(),
        version: VERSION.into(),
        kind,
        display_name: id.into(),
        files: vec![ExtensionFile {
            path: path.into(),
            size: bytes.len() as u64,
            blake3: blake3::hash(bytes).to_hex().to_string(),
        }],
        entry_points: vec![path.into()],
        platforms: Vec::new(),
        provides: vec![capability.into()],
        permissions: Vec::new(),
        overlay: None,
        config_schema: None,
        game_settings_schema: None,
        remote,
        service: None,
    };

    let folder = bed.path(&format!("data/extensions/{id}/{VERSION}"));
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
    /// What each start was given.
    pub specs: Mutex<Vec<SpawnSpec>>,
}

impl SidecarRunner for FakeSidecars {
    fn spawn(&self, spec: SpawnSpec) -> Result<Box<dyn SidecarProcess>, SpawnError> {
        self.spawns.fetch_add(1, Ordering::SeqCst);
        self.specs.lock().unwrap().push(spec);
        let (process, remote) = fake_process(Arc::clone(&self.killed));
        let Remote {
            stdin: their_stdin,
            stdout: mut their_stdout,
            stderr: their_stderr,
            exit,
        } = remote;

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
        Ok(process)
    }
}

/// The sidecar's ends of a fake process.
pub(crate) struct Remote {
    pub stdin: DuplexStream,
    pub stdout: DuplexStream,
    pub stderr: DuplexStream,
    pub exit: watch::Sender<bool>,
}

/// A process that exists only in memory, and the other ends of its pipes.
pub(crate) fn fake_process(killed: Arc<AtomicBool>) -> (Box<dyn SidecarProcess>, Remote) {
    let (stdin, their_stdin) = duplex(64 * 1024);
    let (their_stdout, stdout) = duplex(64 * 1024);
    let (their_stderr, stderr) = duplex(64 * 1024);
    let exit = watch::Sender::new(false);
    let process = FakeSidecar {
        pipes: Some(SidecarPipes {
            stdin: Box::new(stdin),
            stdout: Box::new(stdout),
            stderr: Box::new(stderr),
        }),
        exit: exit.clone(),
        killed,
    };
    let remote = Remote {
        stdin: their_stdin,
        stdout: their_stdout,
        stderr: their_stderr,
        exit,
    };
    (Box::new(process), remote)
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
