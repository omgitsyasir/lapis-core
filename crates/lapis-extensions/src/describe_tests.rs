use std::path::Path;

use lapis_domain::{ActionKind, ArtworkKind, CanonicalId};
use lapis_transfers::{CancelSignal, ProgressReporter, ProviderError};
use serde_json::json;
use tokio::io::AsyncWriteExt;

use super::*;
use crate::SidecarConfig;
use crate::session::drive_as;
use crate::test_support::fake_sidecar;

const MIB: usize = 1024 * 1024;

/// Runs a `describe` against a sidecar that answers `result`.
async fn answer(result: String) -> Result<Description, ProviderError> {
    let (process, mut remote) = fake_sidecar();
    let (_cancel, signal) = CancelSignal::new();
    let task = tokio::spawn(drive_as(
        Box::new(process),
        b"{\"id\":1,\"method\":\"describe\"}\n".to_vec(),
        SidecarConfig::default(),
        ProgressReporter::default(),
        signal,
        MAX_DESCRIBE_LINE,
        description,
    ));
    remote.read().await.unwrap();
    let line = format!(r#"{{"jsonrpc":"2.0","id":1,"result":{result}}}"#) + "\n";
    // The host stops reading a line that is too long, so the write may fail.
    let _ = remote.stdout.write_all(line.as_bytes()).await;
    remote.exit.send_replace(true);
    task.await.unwrap()
}

#[test]
fn the_request_is_one_line_with_every_param() {
    let request = DescribeRequest {
        canonical_id: CanonicalId::steam(70),
        title: "Two\nlines".into(),
        language: "pt-BR".into(),
        staging_dir: "staging".into(),
    };
    let line = describe_line("metadata:steam", &request, Path::new("data")).unwrap();
    assert_eq!(line.iter().filter(|b| **b == b'\n').count(), 1);
    let sent: serde_json::Value = serde_json::from_slice(&line).unwrap();
    assert_eq!(sent["method"], "describe");
    assert_eq!(sent["id"], 1);
    assert_eq!(
        sent["params"],
        json!({
            "protocolVersion": 1,
            "capability": "metadata:steam",
            "canonicalId": "steam:70",
            "title": "Two\nlines",
            "language": "pt-BR",
            "stagingDir": "staging",
            "dataDir": "data",
        })
    );
}

#[test]
fn every_member_is_optional_and_unknown_ones_are_ignored() {
    assert_eq!(description(json!({})).unwrap(), Description::default());
    let read = description(json!({
        "scripts": {"preLaunch": {"path": "x.sh"}},
        "metadata": {"description": "Text"},
        "artwork": [{"kind": "Poster", "file": "art/a.png"}],
        "actions": [{"name": "Play", "executable": "a.exe", "kind": "launcher", "arch": 7}],
        "availableVersion": {"buildId": 9},
        "dlc": [{"name": "More", "owned": true}],
        "achievements": [{"apiName": "A", "name": "First"}],
    }))
    .unwrap();
    assert_eq!(read.metadata.unwrap().description.unwrap(), "Text");
    assert_eq!(read.artwork[0].kind, ArtworkKind::Poster);
    assert_eq!(read.artwork[0].file.as_deref(), Some("art/a.png"));
    assert_eq!(read.actions[0].kind, ActionKind::Other);
    assert_eq!(read.actions[0].arch, None);
    assert_eq!(read.available_version, None, "a bad version is dropped");
    assert_eq!(read.dlc[0].name, "More");
    assert_eq!(read.achievements[0].api_name, "A");

    for broken in [
        json!([]),
        json!({"artwork": [{"file": "a.png"}]}),
        json!({"savePaths": [{"include": "*.sav"}]}),
        json!({"savePathHints": {"rule": {}}}),
    ] {
        assert!(description(broken.clone()).is_err(), "{broken}");
    }
}

#[test]
fn hints_are_kept_raw_and_an_omitted_member_is_none() {
    let read = description(json!({
        "savePathHints": [{"rule": {"path": "%APPDATA%/G"}, "reason": "store"}, 7, "x"],
        "configPathHints": [],
    }))
    .unwrap();
    let hints = read.save_path_hints.unwrap();
    assert_eq!(hints.len(), 3);
    assert_eq!(hints[0]["rule"]["path"], "%APPDATA%/G");
    assert_eq!(read.config_path_hints, Some(Vec::new()));
    assert_eq!(description(json!({})).unwrap().save_path_hints, None);
}

#[tokio::test]
async fn a_long_description_is_read_up_to_its_limit() {
    let result = |bytes: usize| {
        let text = "x".repeat(bytes);
        format!(r#"{{"metadata":{{"description":"{text}"}}}}"#)
    };
    let read = answer(result(3 * MIB)).await.unwrap();
    assert_eq!(read.metadata.unwrap().description.unwrap().len(), 3 * MIB);

    let error = answer(result(8 * MIB)).await.unwrap_err();
    assert_eq!(error.code, "sidecar.protocol");
    assert!(error.message.contains("8 MiB"), "{}", error.message);
}

#[tokio::test]
async fn a_result_that_cannot_be_read_breaks_the_protocol() {
    let error = answer(r#"{"actions":7}"#.into()).await.unwrap_err();
    assert_eq!(error.code, "sidecar.protocol");
    assert!(!error.retryable);
}

#[test]
fn the_hints_fixture_matches_the_schema_and_reads() {
    const SCHEMA: &str = include_str!("../../../protocol/v1/lapis-describe.schema.json");
    const FIXTURE: &str = include_str!("../../../protocol/v1/fixtures/sidecar/describe/hints.json");
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    let result = fixture["exchange"][1]["expect"]["result"].clone();
    let schema: serde_json::Value = serde_json::from_str(SCHEMA).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    assert!(validator.is_valid(&result));
    let mut bad = result.clone();
    bad["savePathHints"][0]["reason"] = json!("");
    assert!(!validator.is_valid(&bad));

    let read = description(result).unwrap();
    assert_eq!(read.save_path_hints.unwrap().len(), 2);
    assert_eq!(read.config_path_hints.unwrap().len(), 2);
}
