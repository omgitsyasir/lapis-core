use uuid::Uuid;

use super::*;
use crate::settings_keys::{OVERLAY_BINDINGS_PREFIX, PROCESSOR_SETTINGS_KEY, RUN_RECORD_PREFIX};

#[test]
fn names_come_from_specs_byte_for_byte() {
    let id = Uuid::from_u128(7);
    let fixed = SettingName::of(&PROCESSOR_SETTINGS_KEY);
    assert_eq!(fixed.as_str(), "processor.settings");
    assert_eq!(fixed.suffix(), "");

    let scoped = SettingName::scoped(&OVERLAY_BINDINGS_PREFIX, id);
    assert_eq!(scoped.as_str(), format!("overlay.bindings.{id}"));
    assert_eq!(scoped.suffix(), id.to_string());

    let key = SettingKey::<String>::scoped(&RUN_RECORD_PREFIX, id);
    assert_eq!(key.as_str(), format!("launch.run.{id}"));
    assert_eq!(key.clone().into_name(), *key.name());
    assert_eq!(device_id_key().as_str(), "engine.deviceId");
    assert_eq!(ipc_endpoint_key().as_str(), "engine.ipcEndpoint");
    assert_eq!(host_language_key().as_str(), "host.language");
}

#[test]
fn listed_keys_are_known_only_under_a_registered_spec() {
    let listed = SettingName::from_listed(&RUN_RECORD_PREFIX, "launch.run.abc").unwrap();
    assert_eq!(listed.suffix(), "abc");
    assert!(SettingName::from_listed(&RUN_RECORD_PREFIX, "launch.runs.abc").is_none());

    let any = SettingName::from_registry("overlay.bindings.x").unwrap();
    assert_eq!(any.suffix(), "x");
    assert_eq!(
        SettingName::from_registry("scripts.settings")
            .unwrap()
            .suffix(),
        ""
    );
    assert!(SettingName::from_registry("scripts.settings.x").is_none());
    assert!(SettingName::from_registry("unknown").is_none());
}

#[test]
fn the_sync_interval_reads_as_15_unless_it_is_within_range() {
    assert_eq!(sync_interval_key().as_str(), "sync.intervalMinutes");
    assert_eq!(sync_interval_minutes(None), 15);
    assert_eq!(sync_interval_minutes(Some(0)), 15);
    assert_eq!(sync_interval_minutes(Some(1441)), 15);
    assert_eq!(sync_interval_minutes(Some(1)), 1);
    assert_eq!(sync_interval_minutes(Some(1440)), 1440);
    assert_eq!(sync_interval_minutes(Some(60)), 60);
}
