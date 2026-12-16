//! The `prepare` line, its result, the plan of a pack, and running it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use lapis_domain::{ConnectivityState, ExtensionKind, ExtensionManifest, OverlayRules};
use lapis_domain::{ReplaceRule, StoreIdentity};
use serde_json::{Value, json};
use tokio::sync::watch;

use super::*;
use crate::test_support::{Fixture, fake_sidecar, install, manifest, pack, write};
use crate::{
    PreparePlan, SidecarConfig, SidecarHost, SidecarProcess, SidecarRunner, SpawnError, SpawnSpec,
};

const FILES: &[(&str, &[u8])] = &[
    ("files/steam_api64.dll", b"emulator"),
    ("bin/prep.exe", b"program"),
];

pub(crate) fn request(language: Option<&str>, identity: bool) -> PrepareRequest {
    PrepareRequest {
        game_id: "4a1c0b52-0000-4000-8000-000000000001".into(),
        canonical_id: CanonicalId::parse("steam:70").unwrap(),
        title: "Half-Life".into(),
        install_dir: PathBuf::from("/games/hl"),
        staging_dir: PathBuf::from("/data/overlay-staging/x/pack"),
        target_dirs: vec![String::new(), "bin".into()],
        metadata: json!({"developers": ["Valve"]}),
        achievements: vec![PrepareAchievement {
            api_name: "WIN".into(),
            name: "Win".into(),
            description: None,
            hidden: false,
            icon_path: None,
            unlocked_at: None,
        }],
        stats: Vec::new(),
        dlc: Vec::new(),
        language: language.map(Into::into),
        store_identity: identity.then(|| StoreIdentity {
            platform: "steam".into(),
            user_id: "1".into(),
            ..Default::default()
        }),
    }
}

fn sent(request: &PrepareRequest) -> Value {
    let line = prepare_line(request, Path::new("/data/extension-data/pack")).unwrap();
    assert_eq!(line.last(), Some(&b'\n'));
    serde_json::from_slice(&line).unwrap()
}

#[test]
fn the_line_carries_every_param_and_omits_what_is_unset() {
    let line = sent(&request(Some("de"), true));
    assert_eq!(
        (line["method"].clone(), line["id"].clone()),
        (json!("prepare"), json!(1))
    );
    let params = &line["params"];
    assert_eq!(params["protocolVersion"], 1);
    assert_eq!(params["dataDir"], "/data/extension-data/pack");
    assert_eq!(params["canonicalId"], "steam:70");
    assert_eq!(params["targetDirs"], json!(["", "bin"]));
    assert_eq!(params["stats"], json!([]));
    assert_eq!(
        params["achievements"][0],
        json!({"apiName": "WIN", "name": "Win", "hidden": false})
    );
    assert_eq!(params["language"], "de");
    assert_eq!(params["storeIdentity"]["userId"], "1");

    let bare = sent(&request(None, false));
    assert!(bare["params"].get("language").is_none());
    assert!(bare["params"].get("storeIdentity").is_none());
}

#[test]
fn the_result_is_a_list_of_files() {
    let files = prepared_files(json!({"files": ["a/b.json", "c.txt"], "extra": 1})).unwrap();
    assert_eq!(files, ["a/b.json", "c.txt"]);
    for bad in [json!({}), json!({"files": [1]}), json!([]), json!("x")] {
        assert!(prepared_files(bad).is_err());
    }
}

fn prep_pack(edit: impl FnOnce(&mut ExtensionManifest)) -> ExtensionManifest {
    let mut pack = pack("Lapis.Prep", "1.0.0");
    pack.files = manifest("x", ExtensionKind::Overlay, FILES).files;
    pack.entry_points = vec!["bin/prep.exe".into()];
    pack.overlay = Some(OverlayRules {
        replace: vec![ReplaceRule {
            target: "steam_api64.dll".into(),
            source: "files/steam_api64.dll".into(),
            arch: None,
        }],
        prepare: true,
        ..Default::default()
    });
    edit(&mut pack);
    pack
}

fn setup(manifest: &ExtensionManifest) -> (Fixture, PathBuf) {
    let fixture = Fixture::new();
    install(&fixture.root, manifest, FILES);
    fixture.reload();
    fixture.enable(&manifest.id);
    let game = fixture.dir.path().join("game");
    write(&game.join("steam_api64.dll"), b"root");
    write(&game.join("bin/x64/Steam_Api64.dll"), b"nested");
    write(&game.join(".lancommander/steam_api64.dll"), b"own");
    (fixture, game)
}

#[test]
fn the_plan_names_the_program_and_the_folders_of_the_replaced_files() {
    let (fixture, game) = setup(&prep_pack(|p| {
        if let Some(o) = p.overlay.as_mut() {
            o.prepare_optional = true;
        }
    }));
    let plan: PreparePlan = fixture
        .manager
        .prepare_plan("lapis.prep", &game)
        .unwrap()
        .unwrap();
    assert!(plan.optional);
    assert_eq!(plan.target_dirs, ["", "bin/x64"]);
    assert!(plan.target.program.ends_with("bin/prep.exe"));
    assert!(plan.target.program.is_absolute());

    let (plain, game) = setup(&prep_pack(|p| {
        if let Some(o) = p.overlay.as_mut() {
            o.prepare = false;
        }
    }));
    assert_eq!(
        plain.manager.prepare_plan("lapis.prep", &game).unwrap(),
        None
    );

    fixture.manager.set_enabled("lapis.prep", false).unwrap();
    assert!(fixture.manager.prepare_plan("lapis.prep", &game).is_err());
}

/// What each spawned sidecar does after reading its request.
#[derive(Debug, Clone, Copy)]
enum Act {
    Answer(&'static str),
    Exit,
    Silent,
}

#[derive(Debug)]
struct Scripted(Act);

impl SidecarRunner for Scripted {
    fn spawn(&self, _spec: SpawnSpec) -> Result<Box<dyn SidecarProcess>, SpawnError> {
        let (process, mut remote) = fake_sidecar();
        let act = self.0;
        tokio::spawn(async move {
            let _ = remote.read().await;
            match act {
                Act::Answer(line) => {
                    remote.send(line).await;
                    // Stdin closes after the response, and a sidecar exits then.
                    assert!(remote.read().await.is_none());
                    remote.exit.send_replace(true);
                }
                Act::Exit => {
                    remote.exit.send_replace(true);
                    drop(remote);
                }
                Act::Silent => {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                }
            }
        });
        Ok(Box::new(process))
    }
}

async fn run(act: Act) -> Result<Vec<String>, lapis_transfers::ProviderError> {
    let (fixture, game) = setup(&prep_pack(|_| {}));
    let plan = fixture
        .manager
        .prepare_plan("lapis.prep", &game)
        .unwrap()
        .unwrap();
    let host = SidecarHost::new(
        Arc::clone(&fixture.manager),
        Arc::new(Scripted(act)),
        fixture.dir.path().join("data"),
        watch::Sender::new(ConnectivityState::default()).subscribe(),
        SidecarConfig {
            prepare_timeout: Duration::from_millis(300),
            ..SidecarConfig::default()
        },
    );
    host.run_prepare(plan.target, request(None, false)).await
}

#[tokio::test]
async fn running_prepare_returns_the_files_or_the_failure() {
    assert_eq!(
        SidecarConfig::default().prepare_timeout,
        Duration::from_secs(30)
    );
    assert_eq!(PREPARE_TIMEOUT, Duration::from_secs(30));
    let ok = run(Act::Answer(
        r#"{"jsonrpc":"2.0","id":1,"result":{"files":["a.txt"]}}"#,
    ));
    assert_eq!(ok.await.unwrap(), ["a.txt"]);

    let error = r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"no","data":{"code":"emu.broken"}}}"#;
    assert_eq!(
        run(Act::Answer(error)).await.unwrap_err().code,
        "emu.broken"
    );
    assert_eq!(run(Act::Exit).await.unwrap_err().code, "sidecar.exited");
    assert_eq!(run(Act::Silent).await.unwrap_err().code, "sidecar.timedOut");
}
