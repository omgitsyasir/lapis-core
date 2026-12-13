use lapis_domain::{AddRule, OverlayRules, Permission, ReplaceRule};

use super::*;
use crate::test_support::manifest;

fn legacy() -> ExtensionManifest {
    let mut legacy = manifest(
        "lapis.presets",
        ExtensionKind::ManifestSource,
        &[("b.sh", b"b"), ("B.json", b"{}")],
    );
    legacy.display_name = "My Presets".into();
    legacy.platforms = vec!["Windows".into(), "linux".into()];
    legacy.entry_points = vec!["b.sh".into()];
    for file in &mut legacy.files {
        file.blake3 = file.blake3.to_uppercase();
    }
    legacy
}

fn text(manifest: &ExtensionManifest) -> String {
    String::from_utf8(canonical_bytes(manifest)).unwrap()
}

#[test]
fn a_manifest_without_the_newer_fields_keeps_its_bytes() {
    let expected = format!(
        "lapis-ext-v1\n\
         id\tlapis.presets\n\
         version\t1.0.0\n\
         kind\tmanifestsource\n\
         name\tMy Presets\n\
         publisher\t\n\
         platform\tlinux\n\
         platform\twindows\n\
         entry\tb.sh\n\
         file\t2\t{}\tB.json\n\
         file\t1\t{}\tb.sh\n",
        lapis_fs::hash_bytes(b"{}"),
        lapis_fs::hash_bytes(b"b"),
    );
    assert_eq!(text(&legacy()), expected);
}

#[test]
fn a_metadata_provider_signs_its_own_kind_line() {
    let mut provider = legacy();
    provider.kind = ExtensionKind::MetadataProvider;
    assert!(text(&provider).contains("\nkind\tmetadataprovider\n"));
}

#[test]
fn capabilities_permissions_and_rules_are_signed() {
    let mut full = legacy();
    full.provides = vec!["manifest-source:b".into(), "manifest-source:a".into()];
    full.permissions = vec![Permission::Server, Permission::GameFiles];
    full.overlay = Some(OverlayRules {
        replace: vec![ReplaceRule {
            target: "a.dll".into(),
            source: "B.json".into(),
        }],
        add: Vec::new(),
    });
    let bytes = text(&full);
    assert!(bytes.starts_with(&text(&legacy())));
    assert!(bytes.ends_with(
        "provides\tmanifest-source:a\n\
         provides\tmanifest-source:b\n\
         permission\tgameFiles\n\
         permission\tserver\n\
         replace\ta.dll\tB.json\n"
    ));

    let changes: [fn(&mut ExtensionManifest); 3] = [
        |m| m.provides[0] = "manifest-source:c".into(),
        |m| m.permissions[0] = Permission::Network,
        |m| m.overlay.as_mut().unwrap().replace[0].source = "b.sh".into(),
    ];
    for change in changes {
        let mut changed = full.clone();
        change(&mut changed);
        assert_ne!(text(&changed), bytes);
    }
}

#[test]
fn add_lines_follow_replace_lines_in_order_and_are_signed() {
    let rule = |path: &str, beside: Option<&str>| AddRule {
        path: path.into(),
        source: "B.json".into(),
        beside: beside.map(Into::into),
    };
    let mut full = legacy();
    full.overlay = Some(OverlayRules {
        replace: Vec::new(),
        add: vec![
            rule("b.txt", None),
            rule("a.txt", Some("x.dll")),
            rule("a.txt", None),
        ],
    });
    let bytes = text(&full);
    assert!(bytes.ends_with(
        "add\ta.txt\tB.json\t\n\
         add\ta.txt\tB.json\tx.dll\n\
         add\tb.txt\tB.json\t\n"
    ));

    let changes: [fn(&mut AddRule); 3] = [
        |r| r.path = "c.txt".into(),
        |r| r.source = "b.sh".into(),
        |r| r.beside = Some("y.dll".into()),
    ];
    for change in changes {
        let mut changed = full.clone();
        change(&mut changed.overlay.as_mut().unwrap().add[0]);
        assert_ne!(text(&changed), bytes);
    }
}

#[test]
fn a_companion_signs_its_own_kind_line() {
    let mut companion = legacy();
    companion.kind = ExtensionKind::Companion;
    assert!(text(&companion).contains("\nkind\tcompanion\n"));
}
