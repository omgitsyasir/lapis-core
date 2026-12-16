//! A prepare pack in an engine whose sidecars act out a script.

use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_domain::{
    ExtensionFile, ExtensionKind, ExtensionManifest, OverlayBinding, OverlayRules, Permission,
    ReplaceRule,
};
use lapis_extensions::{
    MANIFEST_NAME, SidecarConfig, SidecarProcess, SidecarRunner, SpawnError, SpawnSpec,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::LapisEngine;
use crate::test_sidecar::fake_process;
use crate::test_support::Bed;

const PACK: &str = "Prep";
const FILES: &[(&str, &[u8])] = &[("files/emu.dll", b"emulator"), ("bin/prep.exe", b"prog")];

/// What each prepare sidecar does once it has read its request.
#[derive(Debug, Clone)]
pub(crate) enum Act {
    /// Writes each `(path, text)` into the staging folder and returns `files`.
    Stage(Vec<(&'static str, &'static str)>, Vec<&'static str>),
    Error,
    Exit,
    Hang,
}

/// Sidecars that act out `act`, keeping each request and whether staging was empty then.
#[derive(Debug)]
pub(crate) struct Prepares {
    act: Act,
    pub sent: Arc<Mutex<Vec<(Value, bool)>>>,
}

impl SidecarRunner for Prepares {
    fn spawn(&self, _spec: SpawnSpec) -> Result<Box<dyn SidecarProcess>, SpawnError> {
        let (process, remote) = fake_process(Arc::default());
        let (act, sent) = (self.act.clone(), Arc::clone(&self.sent));
        tokio::spawn(async move {
            let (_stderr, mut stdout, exit) = (remote.stderr, remote.stdout, remote.exit);
            let mut lines = BufReader::new(remote.stdin).lines();
            let line = lines.next_line().await.unwrap().unwrap();
            let request: Value = serde_json::from_str(&line).unwrap();
            let staging =
                std::path::PathBuf::from(request["params"]["stagingDir"].as_str().unwrap());
            let empty = fs::read_dir(&staging).unwrap().next().is_none();
            sent.lock().unwrap().push((request, empty));
            let reply = match act {
                Act::Stage(staged, files) => {
                    for (path, text) in staged {
                        fs::create_dir_all(staging.join(path).parent().unwrap()).unwrap();
                        fs::write(staging.join(path), text).unwrap();
                    }
                    json!({"jsonrpc": "2.0", "id": 1, "result": {"files": files}})
                }
                Act::Error => json!({"jsonrpc": "2.0", "id": 1,
                    "error": {"code": -32000, "message": "no template"}}),
                Act::Exit => {
                    exit.send_replace(true);
                    return;
                }
                Act::Hang => {
                    exit.subscribe().wait_for(|e| *e).await.unwrap();
                    return;
                }
            };
            stdout
                .write_all(format!("{reply}\n").as_bytes())
                .await
                .unwrap();
            exit.send_replace(true);
        });
        Ok(process)
    }
}

/// Installs the pack (replacing `emu.dll`, with `prepare`) and opens an engine whose
/// sidecars act out `act`, with the pack enabled and bound to the game `games/70`.
pub(crate) async fn setup(
    bed: &Bed,
    act: Act,
    edit: impl FnOnce(&mut OverlayRules),
) -> (LapisEngine, Arc<Mutex<Vec<(Value, bool)>>>, uuid::Uuid) {
    let mut rules = OverlayRules {
        replace: vec![ReplaceRule {
            target: "emu.dll".into(),
            source: "files/emu.dll".into(),
            arch: None,
        }],
        prepare: true,
        ..Default::default()
    };
    edit(&mut rules);
    let manifest = ExtensionManifest {
        schema_version: 2,
        id: PACK.into(),
        version: "1.0.0".into(),
        kind: ExtensionKind::Overlay,
        display_name: PACK.into(),
        files: FILES
            .iter()
            .map(|(path, bytes)| ExtensionFile {
                path: (*path).into(),
                size: bytes.len() as u64,
                blake3: blake3::hash(bytes).to_hex().to_string(),
            })
            .collect(),
        entry_points: vec!["bin/prep.exe".into()],
        platforms: Vec::new(),
        provides: vec!["overlay:prep".into()],
        permissions: vec![Permission::GameFiles],
        overlay: Some(rules),
        config_schema: None,
        game_settings_schema: None,
        remote: None,
        service: None,
    };
    let folder = bed.path(&format!("data/extensions/{PACK}/1.0.0"));
    for (path, bytes) in FILES {
        fs::create_dir_all(folder.join(path).parent().unwrap()).unwrap();
        fs::write(folder.join(path), bytes).unwrap();
    }
    fs::write(
        folder.join(MANIFEST_NAME),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();

    let id = bed.game(70);
    let sent = Arc::default();
    let mut config = bed.config();
    let act = Prepares {
        act,
        sent: Arc::clone(&sent),
    };
    config.sidecar_runner = Arc::new(act);
    config.sidecar = SidecarConfig {
        prepare_timeout: Duration::from_millis(300),
        ..config.sidecar
    };
    let (engine, _) = LapisEngine::open(config).await.unwrap();
    engine.set_enabled(PACK, true).await.unwrap();
    let binding = OverlayBinding {
        extension_id: PACK.into(),
        ..Default::default()
    };
    engine.set_game_overlays(id, vec![binding]).await.unwrap();
    (engine, sent, id)
}

pub(crate) fn staged(files: &[&'static str]) -> Act {
    Act::Stage(
        files.iter().map(|f| (*f, "staged")).collect(),
        files.to_vec(),
    )
}
