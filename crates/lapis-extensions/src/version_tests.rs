use std::path::Path;

use serde_json::{Value, json};

use super::*;

const SCHEMA: &str = include_str!("../../../protocol/v1/lapis-version.schema.json");

fn valid(instance: &Value) -> bool {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    jsonschema::validator_for(&schema)
        .unwrap()
        .is_valid(instance)
}

fn request(branch: Option<&str>) -> VersionRequest {
    VersionRequest {
        canonical_id: CanonicalId::steam(70),
        branch: branch.map(str::to_owned),
    }
}

fn sent(line: &[u8]) -> Value {
    assert_eq!(line.iter().filter(|b| **b == b'\n').count(), 1);
    serde_json::from_slice(line).unwrap()
}

fn data_dir() -> &'static Path {
    if cfg!(windows) {
        Path::new("C:\\data")
    } else {
        Path::new("/data")
    }
}

#[test]
fn the_request_has_every_param_and_omits_a_default_branch() {
    let line = sent(&version_line("metadata:steam", &request(Some("beta")), data_dir()).unwrap());
    assert_eq!(line["method"], "version");
    assert_eq!(line["id"], 1);
    assert_eq!(line["params"]["protocolVersion"], 1);
    assert_eq!(line["params"]["capability"], "metadata:steam");
    assert_eq!(line["params"]["canonicalId"], "steam:70");
    assert_eq!(line["params"]["branch"], "beta");
    assert!(data_dir().is_absolute());
    assert_eq!(line["params"]["dataDir"], data_dir().to_str().unwrap());

    let none = sent(&version_line("metadata:steam", &request(None), data_dir()).unwrap());
    assert!(none["params"].get("branch").is_none());
}

#[test]
fn a_full_answer_is_read() {
    let answer = json!({
        "buildId": "123",
        "branch": "beta",
        "depots": [{"depotId": "71", "manifestId": "9"}, {"depotId": "72"}],
        "extra": true
    });
    assert!(valid(&answer));
    let read = latest(answer).unwrap();

    assert_eq!(read.build_id, "123");
    assert_eq!(read.branch.as_deref(), Some("beta"));
    assert_eq!(read.depots.len(), 2);
    assert_eq!(read.depots[0].manifest_id.as_deref(), Some("9"));
    assert_eq!(read.depots[1].manifest_id, None);
}

#[test]
fn a_bad_shape_or_build_id_is_refused() {
    for broken in [
        json!([]),
        json!("x"),
        json!({}),
        json!({"buildId": 5}),
        json!({"buildId": ""}),
        json!({"buildId": "a b"}),
        json!({"buildId": "x".repeat(65)}),
    ] {
        assert!(latest(broken).is_err());
    }
    assert!(!valid(&json!({"buildId": "a b"})));
    assert!(!valid(
        &json!({"buildId": "1", "depots": [{"depotId": "x"}]})
    ));
}

#[test]
fn bad_branches_and_depots_are_dropped() {
    let read = latest(json!({
        "buildId": "1",
        "branch": "a/b",
        "depots": [
            "no", {"depotId": 5}, {"depotId": "x"}, {"depotId": "1".repeat(21)},
            {"depotId": "10", "manifestId": "bad"}, {"depotId": "10", "manifestId": "2"},
            {"depotId": "11"}
        ]
    }))
    .unwrap();

    assert_eq!(read.branch, None);
    let ids: Vec<_> = read.depots.iter().map(|d| d.depot_id.as_str()).collect();
    assert_eq!(ids, ["10", "11"]);
    assert_eq!(
        read.depots[0].manifest_id, None,
        "the first of a repeated id wins"
    );

    assert!(
        latest(json!({"buildId": "1", "depots": "x"}))
            .unwrap()
            .depots
            .is_empty()
    );
}

#[test]
fn depots_are_truncated_to_256() {
    let many: Vec<Value> = (0..300)
        .map(|n| json!({"depotId": n.to_string()}))
        .collect();
    let read = latest(json!({"buildId": "1", "depots": many})).unwrap();

    assert_eq!(read.depots.len(), 256);
}

#[test]
fn schema_examples_validate() {
    assert!(valid(&json!({"buildId": "12345678"})));
    assert!(valid(&json!({
        "buildId": "1.4.2-rc_1", "branch": "public",
        "depots": [{"depotId": "71", "manifestId": "7446"}], "extra": 1
    })));
    assert!(!valid(&json!({"branch": "x"})));
}
