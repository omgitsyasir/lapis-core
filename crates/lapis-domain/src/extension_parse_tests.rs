use crate::{CoreError, ExtensionKind, ExtensionManifest};

fn json(kind: &str, extra: &str) -> String {
    format!(
        r#"{{
  {extra}
  "id": "lapis.x",
  "version": "1.0.0",
  "kind": "{kind}",
  "displayName": "X",
  "files": [{{ "path": "bin/x", "size": 1, "blake3": "{hash}" }}]
}}"#,
        hash = "a".repeat(64)
    )
}

#[test]
fn a_v1_manifest_with_publisher_fields_parses_and_validates() {
    let text = json(
        "Acquisition",
        r#""schemaVersion": 1, "publisherKey": "abc", "signature": "def","#,
    );
    let manifest = ExtensionManifest::from_json(text.as_bytes()).unwrap();
    assert_eq!(manifest.schema_version, 1);
    manifest.validate().unwrap();
    let written = serde_json::to_string(&manifest).unwrap();
    assert!(!written.contains("publisherKey") && !written.contains("signature"));
}

#[test]
fn a_missing_schema_version_reads_as_1_and_2_validates() {
    let manifest = ExtensionManifest::from_json(json("Companion", "").as_bytes()).unwrap();
    assert_eq!(manifest.schema_version, 1);
    manifest.validate().unwrap();

    let v2 = ExtensionManifest::from_json(json("Companion", r#""schemaVersion": 2,"#).as_bytes())
        .unwrap();
    v2.validate().unwrap();

    let v3 = ExtensionManifest::from_json(json("Companion", r#""schemaVersion": 3,"#).as_bytes())
        .unwrap();
    assert!(matches!(v3.validate(), Err(CoreError::InvalidManifest(_))));
}

#[test]
fn removed_v1_kinds_are_unsupported() {
    for kind in ["Preset", "Discover", "ManifestSource", "SaveSync"] {
        let err = ExtensionManifest::from_json(json(kind, "").as_bytes()).unwrap_err();
        assert_eq!(err, CoreError::UnsupportedKind(kind.into()));
        assert!(
            err.to_string()
                .starts_with(&format!("unsupported kind '{kind}'"))
        );
    }
}

#[test]
fn garbage_and_unknown_kinds_are_invalid_manifests() {
    for text in ["not json".to_owned(), json("Nonsense", "")] {
        let err = ExtensionManifest::from_json(text.as_bytes()).unwrap_err();
        assert!(matches!(err, CoreError::InvalidManifest(_)), "{err:?}");
    }
}

#[test]
fn remote_and_service_have_their_own_prefixes() {
    for (kind, prefix, other) in [
        (ExtensionKind::Remote, "remote", "service"),
        (ExtensionKind::Service, "service", "remote"),
    ] {
        let text = json(&format!("{kind:?}"), r#""schemaVersion": 2,"#);
        let mut manifest = ExtensionManifest::from_json(text.as_bytes()).unwrap();
        assert_eq!(manifest.kind, kind);
        if kind == ExtensionKind::Service {
            manifest.entry_points = vec![manifest.files[0].path.clone()];
        }
        if kind == ExtensionKind::Remote {
            manifest.entry_points = vec![manifest.files[0].path.clone()];
            manifest.remote = Some(crate::RemoteManifest {
                protocol: 1,
                instance_schema: serde_json::json!({"type": "object"}),
                datasets: None,
                max_instances: None,
                max_blob_bytes: None,
                encryption: Default::default(),
            });
        }
        manifest.provides = vec![format!("{prefix}:x")];
        manifest.validate().unwrap();
        manifest.provides = vec![format!("{other}:x")];
        assert!(manifest.validate().is_err(), "{kind:?} providing {other}:x");
    }
}
