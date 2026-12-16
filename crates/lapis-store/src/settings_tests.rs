use lapis_domain::{
    OVERLAY_BINDINGS_PREFIX, OverlayBinding, ScriptsSettings, SettingKey, StoreIdentity,
    overlay_bindings_key, scripts_settings_key, store_identity_key,
};
use uuid::Uuid;

use super::*;

#[test]
fn sets_overwrites_and_removes() {
    let store = Store::open_in_memory().unwrap();
    let key = lapis_domain::host_language_key();
    assert_eq!(store.setting(&key).unwrap(), None);

    store.set_setting(&key, &"en".to_owned()).unwrap();
    store.set_setting(&key, &"de".to_owned()).unwrap();
    assert_eq!(store.setting(&key).unwrap().as_deref(), Some("de"));
    let as_number = SettingKey::<u32>::fixed(&lapis_domain::HOST_LANGUAGE_KEY);
    assert!(store.setting(&as_number).is_err());

    assert!(store.remove_setting(&key).unwrap());
    assert!(!store.remove_setting(&key).unwrap());
}

#[test]
fn lists_keys_by_exact_prefix() {
    let store = Store::open_in_memory().unwrap();
    for key in ["a_b.2", "a_b.1", "axb.1", "A_B.1", "a_", "%"] {
        store.set_raw_setting(key, &0u32).unwrap();
    }

    assert_eq!(store.raw_setting_keys("a_b.").unwrap(), ["a_b.1", "a_b.2"]);
    assert_eq!(store.raw_setting_keys("%").unwrap(), ["%"]);
    assert!(store.raw_setting_keys("none").unwrap().is_empty());
}

#[test]
fn lists_keys_under_a_spec_and_scope() {
    let store = Store::open_in_memory_as(Some("op-device")).unwrap();
    let bindings: Vec<OverlayBinding> = Vec::new();
    for id in [Uuid::from_u128(2), Uuid::from_u128(1)] {
        store
            .set_setting(&overlay_bindings_key(id), &bindings)
            .unwrap();
    }
    store.set_raw_setting("overlay.bindingsX", &0u32).unwrap();
    store.set_raw_setting("overlay.bindings_%", &0u32).unwrap();

    let all = store.setting_keys(&OVERLAY_BINDINGS_PREFIX, "").unwrap();
    let suffixes: Vec<_> = all.iter().map(|k| k.suffix().to_owned()).collect();
    assert_eq!(
        suffixes,
        [
            Uuid::from_u128(1).to_string(),
            Uuid::from_u128(2).to_string()
        ]
    );
    let one = Uuid::from_u128(1).to_string();
    assert_eq!(
        store
            .setting_keys(&OVERLAY_BINDINGS_PREFIX, &one)
            .unwrap()
            .len(),
        1
    );
    assert!(
        store
            .setting_keys(&OVERLAY_BINDINGS_PREFIX, "%")
            .unwrap()
            .is_empty()
    );
    assert_eq!(store.all_setting_keys().unwrap().len(), 4);
}

/// Rows written before the typed API, raw, read back unchanged under the same keys.
#[test]
fn values_stored_before_typed_keys_stay_readable() {
    let store = Store::open_in_memory_as(Some("op-device")).unwrap();
    let game = Uuid::parse_str("8a1c3f4e-0000-4000-8000-000000000001").unwrap();
    let raw = |key: &str, json: &str| {
        store
            .write(|tx| {
                tx.execute(
                    "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, 't')",
                    [key, json],
                )?;
                Ok(())
            })
            .unwrap();
    };
    raw("scripts.settings", r#"{"enabled":true}"#);
    raw(
        &format!("overlay.bindings.{game}"),
        r#"[{"extensionId":"lapis-emu-x","confirmed":true,"extraFiles":[]}]"#,
    );
    raw(
        "launch.storeIdentity.steam",
        r#"{"platform":"steam","userId":"7","accountId":null,"displayName":"P"}"#,
    );

    let scripts: ScriptsSettings = store.setting(&scripts_settings_key()).unwrap().unwrap();
    assert!(scripts.enabled);
    let bindings = store.setting(&overlay_bindings_key(game)).unwrap().unwrap();
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0].extension_id, "lapis-emu-x");
    assert!(bindings[0].confirmed);
    let identity = store
        .setting(&store_identity_key("Steam"))
        .unwrap()
        .unwrap();
    assert_eq!(
        identity,
        StoreIdentity {
            platform: "steam".into(),
            user_id: "7".into(),
            account_id: None,
            display_name: Some("P".into()),
        }
    );
    assert_eq!(
        store.all_setting_keys().unwrap(),
        [
            "launch.storeIdentity.steam".to_owned(),
            format!("overlay.bindings.{game}"),
            "scripts.settings".to_owned(),
        ]
    );
}
