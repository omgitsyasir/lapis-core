use super::*;

fn profile() -> ProfilePayload {
    ProfilePayload::new(Hlc::new(1_700_000_000_000, 0), 1_700_000_000_000, "Ada")
}

fn paths(profile: &ProfilePayload) -> Vec<String> {
    match profile.check() {
        Err(DocumentFormatError::Invalid { paths }) => paths,
        other => panic!("expected invalid, got {other:?}"),
    }
}

#[test]
fn the_display_name_is_1_to_64_bytes_without_controls() {
    let mut p = profile();
    p.display_name = "a".repeat(64);
    assert!(p.check().is_ok());
    p.display_name = "ä".repeat(32);
    assert!(p.check().is_ok());
    p.display_name = "a".repeat(65);
    assert_eq!(paths(&p), ["/displayName"]);
    p.display_name = "ä".repeat(33);
    assert_eq!(paths(&p), ["/displayName"]);
    for bad in ["", "   ", "a\u{202E}b", "a\0b", "\u{200E}", "tab\there"] {
        p.display_name = bad.to_owned();
        assert_eq!(paths(&p), ["/displayName"], "{bad:?}");
    }
    // Spaces around a name that fits once trimmed are not a problem; normalize removes them.
    p.display_name = format!("  {}  ", "a".repeat(64));
    assert!(p.check().is_ok());
    p.normalize();
    assert_eq!(p.display_name.len(), 64);
}

#[test]
fn the_status_is_140_characters_and_560_bytes() {
    let mut p = profile();
    p.status_text = "é".repeat(140);
    assert!(p.check().is_ok());
    p.status_text = "é".repeat(141);
    assert_eq!(paths(&p), ["/statusText"]);
    p.status_text = "😀".repeat(140);
    assert!(p.check().is_ok());
    p.status_text = "😀".repeat(141);
    assert_eq!(paths(&p), ["/statusText"]);
    p.status_text = "hi \u{2067}".into();
    assert_eq!(paths(&p), ["/statusText"]);
    p.status_text = "line\nbreak".into();
    assert_eq!(paths(&p), ["/statusText"]);
    p.status_text = String::new();
    assert!(p.check().is_ok());
}

#[test]
fn the_accent_is_six_hex_digits_in_either_case() {
    let mut p = profile();
    p.accent = Some("#AABBCC".into());
    assert!(p.check().is_ok());
    p.normalize();
    assert_eq!(p.accent.as_deref(), Some("#aabbcc"));
    for bad in ["red", "#abc", "aabbcc", "#aabbcg", "#aabbccdd", ""] {
        p.accent = Some(bad.into());
        assert_eq!(paths(&p), ["/accent"], "{bad}");
    }
    p.accent = None;
    assert!(p.check().is_ok());
}

#[test]
fn store_ids_are_16_at_most_with_a_namespace() {
    let store = |n: &str, i: &str| StoreIdRef {
        namespace: n.into(),
        id: i.into(),
    };
    let mut p = profile();
    p.store_ids = (0..16)
        .map(|i| store("store.a-1", &i.to_string()))
        .collect();
    assert!(p.check().is_ok());
    p.store_ids.push(store("x", "1"));
    assert_eq!(paths(&p), ["/storeIds"]);
    p.store_ids = vec![store("Bad", "1"), store("ok", ""), store("1x", "1")];
    assert_eq!(
        paths(&p),
        [
            "/storeIds/0/namespace",
            "/storeIds/1/id",
            "/storeIds/2/namespace"
        ]
    );
    p.store_ids = vec![store(&"a".repeat(33), &"i".repeat(129))];
    assert_eq!(paths(&p), ["/storeIds/0/namespace", "/storeIds/0/id"]);
}

#[test]
fn the_avatar_names_a_hash_and_a_size_never_bytes() {
    let mut p = profile();
    p.avatar = Some(AvatarRef {
        hash: "ab".repeat(32),
        format: AvatarFormat::Webp,
        size: 10,
    });
    assert!(p.check().is_ok());
    let json = serde_json::to_value(&p).unwrap();
    assert_eq!(json["avatar"]["format"], "webp");
    assert_eq!(json["avatar"].as_object().unwrap().len(), 3);
    p.avatar = Some(AvatarRef {
        hash: "AB".repeat(32),
        format: AvatarFormat::Png,
        size: 0,
    });
    assert_eq!(paths(&p), ["/avatar/hash", "/avatar/size"]);
}

#[test]
fn check_returns_every_bad_path_at_once() {
    let mut p = profile();
    p.display_name = String::new();
    p.status_text = "x".repeat(141);
    p.accent = Some("red".into());
    p.version = "nope".into();
    assert_eq!(
        paths(&p),
        ["/displayName", "/statusText", "/accent", "/version"]
    );
}

#[test]
fn unknown_members_are_dropped_and_defaults_fill_in() {
    let text = br#"{"version":"0000000000000001-000000","issuedAtMs":5,"displayName":"Ada","future":{"a":1},"avatar":{"hash":"HASH","extra":1}}"#;
    // The avatar hash is not valid: the whole document is refused.
    assert!(ProfilePayload::from_payload(text).is_err());
    let text = br#"{"version":"0000000000000001-000000","issuedAtMs":5,"displayName":"Ada","future":{"a":1},"storeIds":[{"namespace":"a","id":"1","more":2}]}"#;
    let p = ProfilePayload::from_payload(text).unwrap();
    assert_eq!(p.status_text, "");
    assert_eq!(p.relay, RelaySettings::default());
    let out = String::from_utf8(p.to_payload().unwrap()).unwrap();
    assert!(!out.contains("future") && !out.contains("more"));
    assert!(!out.contains("avatar") && !out.contains("accent"));
    assert_eq!(ProfilePayload::from_payload(out.as_bytes()).unwrap(), p);
    assert_eq!(
        ProfilePayload::from_payload(b"[]"),
        Err(DocumentFormatError::whole())
    );
}
