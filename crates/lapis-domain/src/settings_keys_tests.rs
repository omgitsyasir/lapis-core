use std::collections::BTreeSet;

use super::*;

const SOURCE: &str = include_str!("settings_keys.rs");

/// The names of the `pub const NAME: FixedSetting|PrefixSetting` items of the source.
fn declared() -> Vec<String> {
    SOURCE
        .lines()
        .filter_map(|line| line.strip_prefix("pub const "))
        .filter(|rest| rest.contains(": FixedSetting") || rest.contains(": PrefixSetting"))
        .filter_map(|rest| rest.split(':').next())
        .map(|name| name.trim().to_owned())
        .collect()
}

#[test]
fn every_declared_spec_is_listed_once() {
    let declared = declared();
    assert_eq!(declared.len(), ALL_SETTINGS.len(), "{declared:?}");
    // Each declared const appears as `&NAME.0,` in ALL_SETTINGS.
    let (_, list) = SOURCE.split_once("pub const ALL_SETTINGS").unwrap();
    for name in &declared {
        assert!(
            list.contains(&format!("&{name}.0,")),
            "{name} is not in ALL_SETTINGS"
        );
    }
}

#[test]
fn names_are_unique_and_never_collide() {
    let names: BTreeSet<_> = ALL_SETTINGS.iter().map(|s| s.name()).collect();
    assert_eq!(names.len(), ALL_SETTINGS.len());
    for spec in ALL_SETTINGS {
        let others = ALL_SETTINGS.iter().filter(|o| o.name() != spec.name());
        for other in others {
            assert!(
                !other.name().starts_with(spec.name()) || spec.kind() == SettingKind::Fixed,
                "{} is under the prefix {}",
                other.name(),
                spec.name()
            );
            if spec.kind() == SettingKind::Fixed {
                assert!(
                    !other.name().starts_with(&format!("{}.", spec.name())),
                    "{} collides with the fixed {}",
                    other.name(),
                    spec.name()
                );
            }
        }
    }
}

#[test]
fn specs_are_complete() {
    for spec in ALL_SETTINGS {
        assert!(!spec.owner().is_empty(), "{}", spec.name());
        assert!(!spec.value_type().is_empty(), "{}", spec.name());
        assert!(!spec.doc().is_empty(), "{}", spec.name());
        assert!(
            !spec.name().contains(char::is_whitespace),
            "{}",
            spec.name()
        );
        match spec.kind() {
            SettingKind::Prefix => assert!(spec.name().ends_with('.'), "{}", spec.name()),
            SettingKind::Fixed => assert!(!spec.name().ends_with('.'), "{}", spec.name()),
        }
    }
}
