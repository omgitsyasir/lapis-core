use super::*;
use crate::{AddRule, OverlayRules, Permission, ReplaceRule};

const JSON: &str = r#"{
  "id": "lapis.fetch",
  "version": "1.0.0",
  "kind": "Acquisition",
  "displayName": "Fetch",
  "files": [{ "path": "data/saves.json", "size": 2, "blake3": "HASH" }],
  "entryPoints": [],
  "platforms": []
}"#;

fn manifest() -> ExtensionManifest {
    serde_json::from_str(&JSON.replace("HASH", &"a".repeat(64))).unwrap()
}

#[test]
fn reads_v1_and_round_trips() {
    let manifest = manifest();
    assert_eq!(manifest.schema_version, 1);
    assert_eq!(manifest.kind, ExtensionKind::Acquisition);
    manifest.validate().unwrap();
    assert!(manifest.is_executable());

    let json = serde_json::to_string(&manifest).unwrap();
    assert!(json.contains("\"schemaVersion\":1"));
    assert_eq!(
        serde_json::from_str::<ExtensionManifest>(&json).unwrap(),
        manifest
    );
}

#[test]
fn anything_that_can_run_is_executable() {
    let mut script = manifest();
    script.files[0].path = "hook.PS1".into();
    assert!(script.is_executable());

    for kind in [ExtensionKind::Remote, ExtensionKind::Service] {
        let mut program = manifest();
        program.kind = kind;
        assert!(program.is_executable(), "{kind:?}");
    }

    let mut overlay = manifest();
    overlay.kind = ExtensionKind::Overlay;
    assert!(overlay.is_executable());

    let mut provider = manifest();
    provider.kind = ExtensionKind::MetadataProvider;
    provider.provides = vec!["metadata:steam".into()];
    provider.validate().unwrap();
    assert!(provider.is_executable());
    let json = serde_json::to_string(&provider).unwrap();
    assert!(json.contains("\"kind\":\"MetadataProvider\""));
}

#[test]
fn refuses_unsafe_or_malformed_manifests() {
    let breakers: [fn(&mut ExtensionManifest); 8] = [
        |m| m.schema_version = 3,
        |m| m.id = "..".into(),
        |m| m.version = "1/2".into(),
        |m| m.files[0].path = "../escape".into(),
        |m| m.files[0].path = "C:/windows".into(),
        |m| m.files[0].blake3 = "zz".into(),
        |m| m.files.push(m.files[0].clone()),
        |m| m.entry_points = vec!["missing.dll".into()],
    ];

    for (index, breaker) in breakers.iter().enumerate() {
        let mut broken = manifest();
        breaker(&mut broken);
        assert!(broken.validate().is_err(), "case {index} should be refused");
    }
}

fn overlay_manifest() -> ExtensionManifest {
    let mut overlay = manifest();
    overlay.kind = ExtensionKind::Overlay;
    overlay.provides = vec!["overlay:steam".into()];
    overlay.permissions = vec![Permission::GameFiles];
    overlay.overlay = Some(OverlayRules {
        replace: vec![ReplaceRule {
            target: "steam_api64.dll".into(),
            source: "data/saves.json".into(),
            arch: None,
        }],
        ..Default::default()
    });
    overlay
}

fn rules(manifest: &mut ExtensionManifest) -> &mut Vec<ReplaceRule> {
    &mut manifest.overlay.as_mut().unwrap().replace
}

#[test]
fn the_newer_fields_stay_out_of_older_manifests() {
    let json = serde_json::to_string(&manifest()).unwrap();
    for key in ["provides", "permissions", "overlay"] {
        assert!(!json.contains(key), "{key} in {json}");
    }

    let overlay = overlay_manifest();
    overlay.validate().unwrap();
    let json = serde_json::to_string(&overlay).unwrap();
    assert!(json.contains("\"permissions\":[\"gameFiles\"]"));
    assert_eq!(
        serde_json::from_str::<ExtensionManifest>(&json).unwrap(),
        overlay
    );
}

#[test]
fn an_unknown_permission_does_not_parse() {
    let json = serde_json::to_string(&overlay_manifest())
        .unwrap()
        .replace("gameFiles", "everything");
    assert!(serde_json::from_str::<ExtensionManifest>(&json).is_err());
}

#[test]
fn refuses_bad_capabilities_rules_and_line_breaks() {
    let breakers: [fn(&mut ExtensionManifest); 15] = [
        |m| m.provides = vec!["remote:steam".into()],
        |m| m.provides = vec!["overlay".into()],
        |m| m.provides = vec!["overlay:Steam".into()],
        |m| m.provides = vec!["overlay:".into()],
        |m| m.provides.push("overlay:steam".into()),
        |m| m.permissions.push(Permission::GameFiles),
        |m| m.permissions.clear(),
        |m| m.kind = ExtensionKind::Acquisition,
        |m| rules(m)[0].source = "data/other.dll".into(),
        |m| rules(m)[0].target = "bin/steam_api64.dll".into(),
        |m| rules(m)[0].target = "..".into(),
        |m| {
            let mut again = rules(m)[0].clone();
            again.target = "STEAM_API64.dll".into();
            rules(m).push(again);
        },
        |m| m.display_name = "a\nfile".into(),
        |m| m.display_name = "a\tfile".into(),
        |m| m.platforms = vec!["linux\n".into()],
    ];

    for (index, breaker) in breakers.iter().enumerate() {
        let mut broken = overlay_manifest();
        if index == 0 {
            // A wrong prefix is refused on its own, without the rules in the way.
            broken.overlay = None;
        }
        breaker(&mut broken);
        assert!(broken.validate().is_err(), "case {index} should be refused");
    }
}

fn add_rule(path: &str, beside: Option<&str>) -> AddRule {
    AddRule {
        path: path.into(),
        source: "data/saves.json".into(),
        beside: beside.map(Into::into),
    }
}

fn adds(manifest: &mut ExtensionManifest) -> &mut Vec<AddRule> {
    &mut manifest.overlay.as_mut().unwrap().add
}

#[test]
fn add_rules_are_checked_and_stay_out_when_there_are_none() {
    let mut overlay = overlay_manifest();
    assert!(!serde_json::to_string(&overlay).unwrap().contains("\"add\""));
    *adds(&mut overlay) = vec![
        add_rule("steam_settings/a.txt", None),
        add_rule("steam_settings/a.txt", Some("steam_api.dll")),
        add_rule("steam_settings/a.txt", Some("steam_api64.dll")),
    ];
    overlay.validate().unwrap();
    let json = serde_json::to_string(&overlay).unwrap();
    assert_eq!(
        serde_json::from_str::<ExtensionManifest>(&json).unwrap(),
        overlay
    );

    let refused = [
        add_rule("../a", None),
        add_rule("/a", None),
        add_rule("C:/a", None),
        add_rule("a\\b", None),
        add_rule(".Lapis-Vanilla/a", None),
        add_rule(".lancommander/a", None),
        add_rule("LAPIS_TREE.json", None),
        add_rule("a", Some("bin/x.dll")),
        add_rule("a", Some("..")),
        add_rule("STEAM_SETTINGS/A.TXT", None),
        add_rule("steam_settings/a.txt", Some("STEAM_API.DLL")),
        AddRule {
            source: "data/other".into(),
            ..add_rule("b", None)
        },
    ];
    for rule in refused {
        let mut broken = overlay.clone();
        adds(&mut broken).push(rule.clone());
        assert!(broken.validate().is_err(), "{rule:?}");
    }
}

#[test]
fn a_v1_manifest_with_old_publisher_fields_still_reads_and_validates() {
    let json = JSON.replace("HASH", &"a".repeat(64)).replace(
        "\"platforms\": []",
        "\"platforms\": [],\n  \"publisherKey\": \"not\\nbase64\",\n  \"signature\": \"\\u0001garbage\"",
    );
    assert!(json.contains("publisherKey"), "{json}");
    let parsed: ExtensionManifest = serde_json::from_str(&json).unwrap();
    parsed.validate().unwrap();
    assert_eq!(parsed, manifest());
    assert!(
        !serde_json::to_string(&parsed)
            .unwrap()
            .contains("signature")
    );
}

#[test]
fn a_companion_is_a_program_with_its_own_capability_prefix() {
    let mut companion = manifest();
    companion.kind = ExtensionKind::Companion;
    companion.provides = vec!["companion:hud".into()];
    companion.validate().unwrap();
    assert!(companion.is_executable());
    let json = serde_json::to_string(&companion).unwrap();
    assert!(json.contains("\"kind\":\"Companion\""));

    companion.provides = vec!["overlay:hud".into()];
    assert!(companion.validate().is_err());
}

#[test]
fn the_source_is_a_camel_case_string_on_the_record() {
    for (source, text) in [
        (ExtensionSource::Bundled, "\"bundled\""),
        (ExtensionSource::Github, "\"github\""),
        (ExtensionSource::File, "\"file\""),
        (ExtensionSource::Folder, "\"folder\""),
    ] {
        assert_eq!(serde_json::to_string(&source).unwrap(), text);
    }
    let record = InstalledExtension {
        id: "x".into(),
        version: "1.0.0".into(),
        kind: ExtensionKind::Companion,
        display_name: "X".into(),
        enabled: false,
        is_executable: true,
        folder: "f".into(),
        source_key: "folder".into(),
        source: ExtensionSource::Folder,
        installed_at: chrono::DateTime::UNIX_EPOCH,
        provides: Vec::new(),
        permissions: Vec::new(),
        problem: None,
    };
    let json = serde_json::to_string(&record).unwrap();
    assert!(json.contains("\"source\":\"folder\""), "{json}");
}
