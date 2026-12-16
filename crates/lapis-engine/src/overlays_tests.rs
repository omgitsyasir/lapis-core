use std::fs;

use lapis_domain::{
    AddRule, DiagnosticFilter, ExtensionFile, ExtensionKind, ExtensionManifest, OverlayBinding,
    OverlayRole, OverlayRules, OverlayTextFile, Permission, ProtectionInfo, ReplaceRule,
};
use lapis_extensions::MANIFEST_NAME;
use uuid::Uuid;

use crate::test_sidecar::install_depot;
use crate::test_support::{Bed, request, wait_until};
use crate::{GameState, LapisEngine};

const PACK: &str = "Emu";

/// Puts a pack that replaces `emu.dll` and adds `cfg/added.txt` beside it.
fn install_pack(bed: &Bed) {
    let (path, bytes): (&str, &[u8]) = ("files/emu.dll", b"emulator");
    let manifest = ExtensionManifest {
        schema_version: 1,
        id: PACK.into(),
        version: "1.0.0".into(),
        kind: ExtensionKind::Overlay,
        display_name: PACK.into(),
        files: vec![ExtensionFile {
            path: path.into(),
            size: bytes.len() as u64,
            blake3: blake3::hash(bytes).to_hex().to_string(),
        }],
        entry_points: Vec::new(),
        platforms: Vec::new(),
        provides: vec!["overlay:emu".into()],
        permissions: vec![Permission::GameFiles],
        overlay: Some(OverlayRules {
            replace: vec![ReplaceRule {
                target: "emu.dll".into(),
                source: path.into(),
                arch: None,
            }],
            add: vec![AddRule {
                path: "cfg/added.txt".into(),
                source: path.into(),
                beside: Some("emu.dll".into()),
            }],
            role: OverlayRole::Emulator,
            emulates: Some("steam".into()),
            ..Default::default()
        }),
        config_schema: None,
        game_settings_schema: None,
        remote: None,
        service: None,
    };

    let folder = bed.path(&format!("data/extensions/{PACK}/1.0.0"));
    fs::create_dir_all(folder.join("files")).unwrap();
    fs::write(folder.join(path), bytes).unwrap();
    let json = serde_json::to_vec(&manifest).unwrap();
    fs::write(folder.join(MANIFEST_NAME), json).unwrap();
}

#[tokio::test]
async fn the_registry_shows_an_overlay_packs_role() {
    let bed = Bed::new();
    install_depot(&bed);
    let engine = enabled(&bed).await;
    engine
        .set_enabled(crate::test_sidecar::ID, true)
        .await
        .unwrap();
    let registry = serde_json::to_value(engine.registry().await.unwrap()).unwrap();
    let overlay = &registry["overlay"][0];
    assert_eq!(overlay["role"], "emulator");
    assert_eq!(overlay["emulates"], "steam");
    assert_eq!(
        (&overlay["prepare"], &overlay["prepareOptional"]),
        (&false.into(), &false.into())
    );
    let acquisition = &registry["acquisition"][0];
    assert_eq!(acquisition["key"], "acquisition:depot");
    assert!(acquisition.get("role").is_none() && acquisition.get("emulates").is_none());
    assert!(acquisition.get("prepare").is_none() && acquisition.get("prepareOptional").is_none());
    engine.shutdown().await;
}

#[tokio::test]
async fn the_registry_shows_whether_an_overlay_pack_prepares() {
    use crate::overlay_prepare::support::{setup, staged};
    for optional in [true, false] {
        let bed = Bed::new();
        let edit = |rules: &mut OverlayRules| rules.prepare_optional = optional;
        let (engine, _, _) = setup(&bed, staged(&[]), edit).await;
        let registry = serde_json::to_value(engine.registry().await.unwrap()).unwrap();
        let overlay = &registry["overlay"][0];
        assert_eq!(overlay["prepare"], true);
        assert_eq!(overlay["prepareOptional"], optional);
        engine.shutdown().await;
    }
}

async fn enabled(bed: &Bed) -> LapisEngine {
    install_pack(bed);
    let (engine, _) = bed.open().await;
    engine.set_enabled(PACK, true).await.unwrap();
    engine
}

fn binding(extra: &[(&str, &str)]) -> OverlayBinding {
    let files = extra.iter().map(|&(path, text)| OverlayTextFile {
        path: path.into(),
        text: text.into(),
    });
    OverlayBinding {
        extension_id: PACK.into(),
        confirmed: false,
        extra_files: files.collect(),
    }
}

#[tokio::test]
async fn bindings_are_checked_before_they_are_stored() {
    let bed = Bed::new();
    let id = bed.game(70);
    install_depot(&bed);
    let engine = enabled(&bed).await;

    let code = async |game, bindings| {
        let refused = engine.set_game_overlays(game, bindings).await;
        refused.unwrap_err().code
    };
    let named = |name: &str| OverlayBinding {
        extension_id: name.into(),
        ..Default::default()
    };
    assert_eq!(
        code(Uuid::new_v4(), vec![binding(&[])]).await,
        "game.notFound"
    );
    assert_eq!(code(id, vec![named("nope")]).await, "extension.notFound");
    assert_eq!(code(id, vec![named("depot")]).await, "extension.notOverlay");

    let long = "x".repeat(256 * 1024 + 1);
    let many: Vec<String> = (0..65).map(|n| format!("{n}.txt")).collect();
    let many: Vec<(&str, &str)> = many.iter().map(|p| (p.as_str(), "")).collect();
    let mut refused = vec![
        vec![binding(&[]), named("EMU")],
        vec![binding(&[("a.txt", &long)])],
        vec![binding(&many)],
        vec![binding(&[("a.txt", "1"), ("A.TXT", "2")])],
    ];
    for path in ["../a", "/a", "C:/a", "a:b", "CON", ".lapis-vanilla/a"] {
        refused.push(vec![binding(&[(path, "x")])]);
    }
    for bindings in refused {
        assert_eq!(code(id, bindings).await, "overlay.invalidBinding");
    }
    assert!(engine.game_overlays(id).await.unwrap().is_empty());

    let kept = vec![binding(&[("cfg/name.txt", "Player")])];
    engine.set_game_overlays(id, kept.clone()).await.unwrap();
    assert_eq!(engine.game_overlays(id).await.unwrap(), kept);
    engine.set_game_overlays(id, Vec::new()).await.unwrap();
    assert!(engine.game_overlays(id).await.unwrap().is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_bound_pack_is_on_only_while_the_game_runs() {
    let bed = Bed::new();
    let id = bed.game(70);
    bed.put("games/70/bin/emu.dll", "original");
    let engine = enabled(&bed).await;
    let bound = vec![binding(&[("cfg/name.txt", "Player")])];
    engine.set_game_overlays(id, bound).await.unwrap();

    engine.launch(request(id)).await.unwrap();

    assert_eq!(bed.read("games/70/bin/emu.dll"), "emulator");
    assert_eq!(bed.read("games/70/bin/cfg/added.txt"), "emulator");
    assert_eq!(bed.read("games/70/cfg/name.txt"), "Player");
    let layers = engine.game(id).await.unwrap().unwrap().overlay.layers;
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].provider_key, "emu");
    assert_eq!(layers[0].files.len(), 3);

    bed.runner.exit(0);
    wait_until(|| !bed.path("games/70/cfg").exists()).await;
    assert_eq!(bed.read("games/70/bin/emu.dll"), "original");
    assert!(!bed.path("games/70/bin/cfg").exists());
    engine.shutdown().await;
    let game = bed.store().game(id).unwrap().unwrap();
    assert_eq!(game.state, GameState::Installed);
    assert!(game.overlay.layers.is_empty());
}

#[tokio::test]
async fn a_protected_title_is_not_overlaid() {
    let bed = Bed::new();
    let drm = |name: &str| ProtectionInfo {
        drm: vec![name.to_owned()],
        ..Default::default()
    };
    let denuvo = bed.seed(70, |g| g.metadata.protection = drm("Denuvo"));
    let kernel = bed.seed(71, |g| {
        g.metadata.protection.anti_cheat = vec!["EasyAntiCheat".into()];
    });
    let installed = bed.game(72);
    bed.put("games/72/EasyAntiCheat/launcher.exe", "MZ");
    let stub = bed.seed(73, |g| g.metadata.protection = drm("SteamStub"));
    for app in [70, 71, 72, 73] {
        bed.put(&format!("games/{app}/emu.dll"), "original");
    }
    let engine = enabled(&bed).await;

    let refusals = [
        (denuvo, 70, "overlay.protectedTitle"),
        (kernel, 71, "overlay.protectedTitle"),
        (installed, 72, "overlay.protectedTitle"),
        (stub, 73, "overlay.needsConfirmation"),
    ];
    for (id, app, code) in refusals {
        let bound = vec![binding(&[])];
        engine.set_game_overlays(id, bound).await.unwrap();
        let refused = engine.launch(request(id)).await.unwrap_err();
        assert_eq!(refused.code, code, "{app}");
        let dll = format!("games/{app}/emu.dll");
        assert_eq!(bed.read(&dll), "original");
        assert!(!bed.path(&format!("games/{app}/cfg")).exists());
    }
    assert!(bed.runner.specs().is_empty());

    engine.set_game_overlays(denuvo, Vec::new()).await.unwrap();
    engine.launch(request(denuvo)).await.unwrap();
    let confirmed = OverlayBinding {
        confirmed: true,
        ..binding(&[])
    };
    let bound = vec![confirmed];
    engine.set_game_overlays(stub, bound).await.unwrap();
    engine.launch(request(stub)).await.unwrap();
    assert_eq!(bed.read("games/73/emu.dll"), "emulator");
    bed.runner.exit(0);
    wait_until(|| bed.read("games/73/emu.dll") == "original").await;
    engine.shutdown().await;
}

#[tokio::test]
async fn overlays_left_behind_are_reported_and_logged_at_open() {
    let bed = Bed::new();
    let id = bed.game(70);
    let marker = serde_json::json!({ "installDir": bed.path("games/70") });
    let marker_key = lapis_domain::SettingKey::scoped(&lapis_domain::OVERLAY_MARKER_PREFIX, id);
    bed.store().set_setting(&marker_key, &marker).unwrap();

    let (engine, report) = bed.open().await;

    assert_eq!(report.launches.stripped_overlays, [id]);
    let logged = engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    assert!(logged.iter().any(|d| d.code == "recovery.strippedOverlay"));
    engine.shutdown().await;
}
