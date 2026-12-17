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

#[test]
fn all_has_nine_and_selectable_the_old_six() {
    assert_eq!(Dataset::ALL.len(), 9);
    assert_eq!(&Dataset::ALL[..6], &Dataset::SELECTABLE[..]);
    assert_eq!(Dataset::ALL[6], Dataset::Identity);
    assert_eq!(Dataset::ALL[7], Dataset::Friends);
    assert_eq!(Dataset::ALL[8], Dataset::JoinMailbox);
    assert_eq!(Dataset::SELECTABLE.len(), 6);
}

#[test]
fn only_identity_and_friends_are_private() {
    for dataset in Dataset::ALL {
        assert_eq!(
            dataset.is_private(),
            matches!(dataset, Dataset::Identity | Dataset::Friends),
            "{dataset:?}"
        );
    }
}

#[test]
fn the_identity_kinds_map_to_their_datasets() {
    for (name, dataset) in [
        ("userKey", Dataset::Identity),
        ("deviceCertificate", Dataset::Identity),
        ("deviceRevocation", Dataset::Identity),
        ("profile", Dataset::Identity),
        ("identitySettings", Dataset::Identity),
        ("keyRotation", Dataset::Identity),
        ("joinRequest", Dataset::JoinMailbox),
        ("joinGrant", Dataset::JoinMailbox),
    ] {
        let kind = OpKind::parse(name).unwrap();
        assert_eq!(kind.dataset(), dataset);
        assert!(dataset.kinds().contains(&kind));
    }
}

#[test]
fn the_friend_kinds_are_the_friends_dataset() {
    assert_eq!(Dataset::Friends.as_str(), "friends");
    for name in ["friend", "friendToken", "invite", "revokedTokens"] {
        let kind = OpKind::parse(name).unwrap();
        assert_eq!(kind.dataset(), Dataset::Friends);
        assert!(Dataset::Friends.kinds().contains(&kind));
    }
}
