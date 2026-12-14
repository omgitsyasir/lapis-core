use super::*;

fn depot(id: &str, manifest: Option<&str>) -> DepotRef {
    DepotRef {
        depot_id: id.into(),
        manifest_id: manifest.map(Into::into),
    }
}

#[test]
fn build_id_is_trimmed_and_not_digit_only() {
    assert_eq!(check_build_id(" 1.4.2-rc_1 ").unwrap(), "1.4.2-rc_1");
    assert_eq!(check_build_id("123456").unwrap(), "123456");
    assert!(check_build_id("").is_err());
    assert!(check_build_id("a b").is_err());
    assert!(check_build_id("é").is_err());
    assert!(check_build_id(&"a".repeat(65)).is_err());
    assert!(check_build_id(&"a".repeat(64)).is_ok());
}

#[test]
fn branch_blank_is_default() {
    assert_eq!(check_branch(None).unwrap(), None);
    assert_eq!(check_branch(Some("  ")).unwrap(), None);
    assert_eq!(check_branch(Some(" beta ")).unwrap(), Some("beta".into()));
    assert!(check_branch(Some("a/b")).is_err());
}

#[test]
fn label_rules() {
    assert_eq!(check_label(Some("  ")).unwrap(), None);
    assert_eq!(
        check_label(Some(" Patch 1 ")).unwrap(),
        Some("Patch 1".into())
    );
    assert!(check_label(Some("a\nb")).is_err());
    assert!(check_label(Some(&"x".repeat(65))).is_err());
}

#[test]
fn depots_rules() {
    let ok = check_depots(vec![depot("1", Some("")), depot("2", Some("99"))]).unwrap();
    assert_eq!(ok[0].manifest_id, None);
    assert_eq!(ok[1].manifest_id.as_deref(), Some("99"));
    assert!(check_depots(vec![depot("x", None)]).is_err());
    assert!(check_depots(vec![depot("", None)]).is_err());
    assert!(check_depots(vec![depot("1", Some("m"))]).is_err());
    assert!(check_depots(vec![depot("1", None), depot("1", None)]).is_err());
    assert!(check_depots(vec![depot(&"1".repeat(21), None)]).is_err());
    let many = (0..257).map(|n| depot(&n.to_string(), None)).collect();
    assert!(check_depots(many).is_err());
}

#[test]
fn source_serializes_lowercase() {
    assert_eq!(
        serde_json::to_string(&VersionSource::Manual).unwrap(),
        "\"manual\""
    );
    assert_eq!(
        serde_json::to_string(&VersionSource::Provider).unwrap(),
        "\"provider\""
    );
}
