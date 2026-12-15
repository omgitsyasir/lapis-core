//! What a companion is told about its extension: its config file and, when stored, its
//! secrets, which nothing prints.

use super::*;
use crate::IpcToken;

const SECRET: &str = "hunter2-very-secret";

fn program(secrets: Option<&str>) -> CompanionProgram {
    CompanionProgram {
        extension_id: "hud".to_owned(),
        program: "hud".into(),
        data_dir: "data".into(),
        config_file: "data/.lapis/extension-config.json".into(),
        secrets: secrets.map(str::to_owned),
    }
}

#[test]
fn secrets_are_passed_only_when_stored() {
    let secrets = format!(r#"{{"/webApiKey":"{SECRET}"}}"#);
    let with = spec(&program(Some(&secrets)), "e", &IpcToken::new(), |_| None).unwrap();
    let passed: serde_json::Value = serde_json::from_str(&with.env[SECRETS_VARIABLE]).unwrap();
    assert_eq!(passed, serde_json::json!({"/webApiKey": SECRET}));
    assert!(!format!("{with:?}").contains(SECRET));

    let without = spec(&program(None), "e", &IpcToken::new(), |_| None).unwrap();
    assert!(!without.env.contains_key(SECRETS_VARIABLE));
}

#[test]
fn debug_never_shows_the_secrets() {
    let secrets = format!(r#"{{"/webApiKey":"{SECRET}"}}"#);
    let shown = format!("{:?}", program(Some(&secrets)));
    assert!(
        !shown.contains(SECRET) && shown.contains("<redacted>"),
        "{shown}"
    );
}
