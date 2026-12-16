use super::*;

#[test]
fn every_kind_belongs_to_exactly_one_dataset() {
    for kind in OpKind::ALL {
        let owners: Vec<Dataset> = Dataset::ALL
            .into_iter()
            .filter(|d| d.kinds().contains(&kind))
            .collect();
        assert_eq!(owners, vec![kind.dataset()], "{kind:?}");
    }
}

#[test]
fn names_round_trip_and_match_the_wire() {
    for dataset in Dataset::ALL {
        assert_eq!(Dataset::parse(dataset.as_str()), Some(dataset));
        let json = serde_json::to_string(&dataset).unwrap();
        assert_eq!(json, format!("\"{}\"", dataset.as_str()));
    }
    assert_eq!(Dataset::parse("nope"), None);
}

#[test]
fn settings_kinds_are_library() {
    for kind in [
        OpKind::GameExtensionSettings,
        OpKind::ExtensionConfig,
        OpKind::HostSettings,
    ] {
        assert_eq!(kind.dataset(), Dataset::Library);
        assert!(Dataset::Library.kinds().contains(&kind));
    }
}
