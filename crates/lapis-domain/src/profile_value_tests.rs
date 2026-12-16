use std::collections::BTreeMap;

use super::*;
use crate::{ConfigFileSwap, ConfigTarget};

#[test]
fn a_profile_becomes_the_documented_value() {
    let mut profile = ConfigProfile::new(
        "Deck",
        ConfigTarget::Device {
            device_id: "d1".into(),
        },
    );
    profile.files = vec![
        ConfigFileSwap {
            live_path: "%APPDATA%/G/a.ini".into(),
            stored_path: "a.ini".into(),
        },
        ConfigFileSwap {
            live_path: "%APPDATA%/G/b.ini".into(),
            stored_path: "b.ini".into(),
        },
    ];
    let game = Uuid::from_u128(1);
    let blobs = BTreeMap::from([(
        "a.ini".to_owned(),
        BlobRef {
            blob: "e".repeat(64),
            size_bytes: 812,
            media_type: None,
        },
    )]);

    let value = profile_op_value(game, &profile, &blobs);

    assert_eq!(value["gameId"], game.to_string());
    assert_eq!(value["name"], "Deck");
    assert_eq!(value["target"]["type"], "device");
    assert_eq!(value["target"]["deviceId"], "d1");
    let files = value["files"].as_array().unwrap();
    assert_eq!(files[0]["blob"], "e".repeat(64));
    assert_eq!(files[0]["sizeBytes"], 812);
    assert_eq!(files[0]["livePath"], "%APPDATA%/G/a.ini");
    // No stored copy yet: only where it goes.
    assert_eq!(
        files[1],
        serde_json::json!({"livePath": "%APPDATA%/G/b.ini"})
    );
}
