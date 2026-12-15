use std::fs;

use lapis_domain::ExtensionKind;
use serde_json::{Value, json};

use crate::config_file_path;
use crate::test_support::{Fixture, install, manifest};

const FILES: &[(&str, &[u8])] = &[("bin/tool.exe", b"program")];
const SECRET: &str = "hunter2-very-secret";

fn fixture() -> Fixture {
    let mut depot = manifest("Depot", ExtensionKind::Acquisition, FILES);
    depot.entry_points = vec!["bin/tool.exe".into()];
    depot.config_schema = Some(json!({"type": "object", "properties": {
        "host": {"type": "string"},
        "port": {"type": "integer", "default": 8080},
        "token": {"type": "string", "format": "secret"}
    }}));
    let fixture = Fixture::new();
    install(&fixture.root, &depot, FILES);
    fixture.reload();
    fixture
}

#[test]
fn the_config_goes_to_the_engine_folder_and_leaves_config_json_alone() {
    let f = fixture();
    let config = json!({"host": "nas", "token": SECRET});
    f.manager.set_extension_config("Depot", &config).unwrap();
    let data_dir = f.dir.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();
    let own = data_dir.join("config.json");
    fs::write(&own, b"{\"the extension's\": true}").unwrap();

    let path = f.manager.write_config_file("depot", &data_dir).unwrap();
    assert_eq!(path, data_dir.join(".lapis").join("extension-config.json"));
    assert_eq!(path, config_file_path(&data_dir));
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains(SECRET), "{text}");
    let written: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(written, json!({"host": "nas", "port": 8080}));
    assert!(fs::metadata(&path).unwrap().permissions().readonly());

    assert_eq!(fs::read(&own).unwrap(), b"{\"the extension's\": true}");
    assert!(!fs::metadata(&own).unwrap().permissions().readonly());
    fs::write(&own, b"changed").unwrap();

    // The read-only file is replaced on the next start.
    f.manager
        .set_extension_config("Depot", &json!({"host": "pc"}))
        .unwrap();
    let again = f.manager.write_config_file("Depot", &data_dir).unwrap();
    let written: Value = serde_json::from_slice(&fs::read(&again).unwrap()).unwrap();
    assert_eq!(written, json!({"host": "pc", "port": 8080}));
    assert_eq!(fs::read(&own).unwrap(), b"changed");
}
