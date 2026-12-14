use std::fs;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signer, SigningKey};
use lapis_domain::{
    ExtensionFile, ExtensionKind, ExtensionManifest, OverlayBinding, OverlayRules, Permission,
    ReplaceRule,
};
use lapis_extensions::{MANIFEST_NAME, canonical_bytes};
use uuid::Uuid;

use crate::LapisEngine;
use crate::probe_dto::ProbeTarget;
use crate::test_sidecar::publisher_key;
use crate::test_support::Bed;

const EMU: &str = "lapis-emu-test";

/// Puts a signed overlay pack named `id` in the default extension folder.
fn install_pack(bed: &Bed, id: &str) {
    let bytes: &[u8] = b"emulator";
    let mut manifest = ExtensionManifest {
        schema_version: 1,
        id: id.into(),
        version: "1.0.0".into(),
        kind: ExtensionKind::Overlay,
        display_name: id.into(),
        files: vec![ExtensionFile {
            path: "files/emu.dll".into(),
            size: bytes.len() as u64,
            blake3: blake3::hash(bytes).to_hex().to_string(),
        }],
        entry_points: Vec::new(),
        platforms: Vec::new(),
        publisher_key: Some(publisher_key()),
        signature: None,
        provides: vec!["overlay:emu".into()],
        permissions: vec![Permission::GameFiles],
        overlay: Some(OverlayRules {
            replace: vec![ReplaceRule {
                target: "emu.dll".into(),
                source: "files/emu.dll".into(),
            }],
            add: Vec::new(),
        }),
    };
    let key = SigningKey::from_bytes(&[7; 32]);
    let signature = key.sign(&canonical_bytes(&manifest));
    manifest.signature = Some(STANDARD.encode(signature.to_bytes()));
    let folder = bed.path(&format!("data/extensions/{id}/1.0.0"));
    fs::create_dir_all(folder.join("files")).unwrap();
    fs::write(folder.join("files/emu.dll"), bytes).unwrap();
    fs::write(
        folder.join(MANIFEST_NAME),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
}

async fn enable(engine: &LapisEngine, id: &str) {
    engine
        .trust_publisher(&publisher_key(), "Tester")
        .await
        .unwrap();
    engine.approve(id, "1.0.0").await.unwrap();
    engine.set_enabled(id, true).await.unwrap();
}

fn bind(id: &str) -> Vec<OverlayBinding> {
    vec![OverlayBinding {
        extension_id: id.into(),
        ..Default::default()
    }]
}

#[tokio::test]
async fn a_game_probe_is_stored_on_the_game() {
    let bed = Bed::new();
    let id = bed.game(70);
    bed.put("games/70/Game 70.exe", "MZ");
    let (engine, _) = bed.open().await;

    let probe = engine
        .probe_game_folder(ProbeTarget::Game(id))
        .await
        .unwrap();
    assert!(probe.probed_at.is_some() && !probe.will_use_emu);
    assert!(probe.exe_candidates.iter().any(|c| c.path == "game.exe"));
    let game = engine.game(id).await.unwrap().unwrap();
    assert_eq!(game.probe, Some(probe));
    engine.shutdown().await;
}

#[tokio::test]
async fn a_path_probe_touches_no_game() {
    let bed = Bed::new();
    let id = bed.game(70);
    bed.put("other/Thing.exe", "MZ");
    let (engine, _) = bed.open().await;

    let probe = engine
        .probe_game_folder(ProbeTarget::Path(bed.path("other")))
        .await
        .unwrap();
    assert_eq!(probe.exe_candidates[0].path, "Thing.exe");
    assert!(!probe.will_use_emu);
    assert_eq!(engine.game(id).await.unwrap().unwrap().probe, None);
    engine.shutdown().await;
}

#[tokio::test]
async fn will_use_emu_needs_steam_api_and_an_enabled_emulator_binding() {
    let bed = Bed::new();
    let with_api = bed.game(70);
    let without_api = bed.game(71);
    bed.put("games/70/steam_api64.dll", "SteamUser023");
    install_pack(&bed, EMU);
    install_pack(&bed, "Plain");
    let (engine, _) = bed.open().await;
    let will = async |id| {
        let probe = engine.probe_game_folder(ProbeTarget::Game(id)).await;
        probe.unwrap().will_use_emu
    };

    // No binding.
    assert!(!will(with_api).await);
    // A binding to an emulator that is installed but not enabled.
    engine
        .set_game_overlays(with_api, Vec::new())
        .await
        .unwrap();
    enable(&engine, EMU).await;
    engine.set_enabled(EMU, false).await.unwrap();
    engine.set_game_overlays(with_api, bind(EMU)).await.unwrap();
    assert!(!will(with_api).await);
    // Enabled.
    engine.set_enabled(EMU, true).await.unwrap();
    assert!(will(with_api).await);
    // No steam_api in the folder.
    engine
        .set_game_overlays(without_api, bind(EMU))
        .await
        .unwrap();
    assert!(!will(without_api).await);
    // An overlay that is not an emulator.
    engine.approve("Plain", "1.0.0").await.unwrap();
    engine.set_enabled("Plain", true).await.unwrap();
    engine
        .set_game_overlays(with_api, bind("Plain"))
        .await
        .unwrap();
    assert!(!will(with_api).await);
    engine.shutdown().await;
}

#[tokio::test]
async fn missing_folders_and_games_have_codes() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;

    let gone = ProbeTarget::Path(bed.path("nope"));
    assert_eq!(
        engine.probe_game_folder(gone).await.unwrap_err().code,
        "game.notInstalled"
    );
    let unknown = ProbeTarget::Game(Uuid::new_v4());
    assert_eq!(
        engine.probe_game_folder(unknown).await.unwrap_err().code,
        "game.notFound"
    );
    fs::remove_dir_all(bed.path("games/70")).unwrap();
    let missing = engine
        .probe_game_folder(ProbeTarget::Game(id))
        .await
        .unwrap_err();
    assert_eq!(missing.code, "game.notInstalled");
    engine.shutdown().await;
}
