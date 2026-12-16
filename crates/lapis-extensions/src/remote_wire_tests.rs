use std::path::Path;

use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::*;

const HASH: &str = "0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f";

fn host() -> Map<String, Value> {
    let mut host = Map::new();
    host.insert(
        "oauthClients".into(),
        json!({"providerA": {"clientId": "abc"}}),
    );
    host.insert("remoteId".into(), json!("not-this"));
    host
}

#[test]
fn the_time_limits_follow_the_table() {
    let secs = |m: &str| time_limit(m).as_secs();
    assert_eq!(secs("initialize"), 10);
    assert_eq!(secs("forget"), 10);
    assert_eq!(secs("lock"), 10);
    assert_eq!(secs("configure"), 60);
    assert_eq!(secs("authorize"), 60);
    assert_eq!(secs("test"), 60);
    assert_eq!(secs("unlock"), 60);
    assert_eq!(secs("hasBlobs"), 60);
    assert_eq!(secs("status"), 30);
    assert_eq!(secs("pushOps"), 120);
    assert_eq!(secs("pullOps"), 120);
    assert_eq!(secs("putBlob"), 1800);
    assert_eq!(secs("getBlob"), 1800);
    assert_eq!(secs("x.custom"), 60);
}

#[test]
fn initialize_carries_the_host_and_its_params() {
    let params = initialize_params("dev", "0.1.0", &["r1".into()], &Map::new());
    assert_eq!(
        params,
        json!({"protocolVersion": 1, "kind": "Remote", "deviceId": "dev", "engineVersion": "0.1.0",
               "remoteIds": ["r1"], "hostParams": {}})
    );
    let with = initialize_params("dev", "0.1.0", &[], &host());
    assert_eq!(
        with["hostParams"]["oauthClients"]["providerA"]["clientId"],
        "abc"
    );
    assert_eq!(initialize_result(&json!({"protocolVersion": 1})), Ok(1));
    assert!(initialize_result(&json!({})).is_err());
    assert!(initialize_result(&json!({"protocolVersion": -1})).is_err());
    assert!(initialize_result(&json!({"protocolVersion": "1"})).is_err());
}

#[test]
fn configure_merges_host_params_but_never_over_its_own_members() {
    let params = ConfigureParams {
        remote_id: "r1".into(),
        config: json!({"bucket": "b"}),
        secrets: BTreeMap::from([("/key".to_owned(), "s3cret".to_owned())]),
        host: host(),
    }
    .to_value();
    assert_eq!(params["remoteId"], "r1");
    assert_eq!(params["config"], json!({"bucket": "b"}));
    assert_eq!(params["secrets"], json!({"/key": "s3cret"}));
    assert_eq!(params["oauthClients"]["providerA"]["clientId"], "abc");

    let plain = ConfigureParams {
        remote_id: "r1".into(),
        config: json!({}),
        secrets: BTreeMap::new(),
        host: Map::new(),
    };
    assert_eq!(
        plain.to_value(),
        json!({"remoteId": "r1", "config": {}, "secrets": {}})
    );
}

#[test]
fn authorize_gets_the_host_params_too() {
    let params = authorize_params("r1", &host());
    assert_eq!(params["remoteId"], "r1");
    assert!(params.get("oauthClients").is_some());
    assert_eq!(
        authorize_params("r1", &Map::new()),
        json!({"remoteId": "r1"})
    );
    assert_eq!(
        authorize_result(&json!({"authUrl": "https://x/y"})),
        Ok("https://x/y".into())
    );
    assert!(authorize_result(&json!({"authUrl": ""})).is_err());
    assert!(authorize_result(&json!({})).is_err());
}

#[test]
fn small_methods_build_and_read_as_documented() {
    assert_eq!(remote_params("r1"), json!({"remoteId": "r1"}));
    let outcome = test_result(&json!({"ok": false, "message": "no"})).unwrap();
    assert_eq!(
        (outcome.ok, outcome.message.as_deref()),
        (false, Some("no"))
    );
    assert!(test_result(&json!({"message": "x"})).is_err());
    let unlock = UnlockParams {
        remote_id: "r1".into(),
        passphrase: "pw".into(),
        create: true,
    };
    assert_eq!(
        unlock.to_value(),
        json!({"remoteId": "r1", "passphrase": "pw", "create": true})
    );
    let status = status_result(&json!({"state": "ok", "usedBytes": 4})).unwrap();
    assert_eq!(status.used_bytes, Some(4));
    assert!(status_result(&json!({"state": "weird"})).is_err());
}

#[test]
fn secrets_never_show_in_debug() {
    let unlock = UnlockParams {
        remote_id: "r1".into(),
        passphrase: "hunter2".into(),
        create: false,
    };
    assert!(!format!("{unlock:?}").contains("hunter2"));
    let configure = ConfigureParams {
        remote_id: "r1".into(),
        config: json!({"bucket": "b"}),
        secrets: BTreeMap::from([("/key".to_owned(), "hunter2".to_owned())]),
        host: host(),
    };
    let shown = format!("{configure:?}");
    assert!(
        !shown.contains("hunter2") && !shown.contains("abc"),
        "{shown}"
    );
    assert!(shown.contains("\"bucket\""));
}

#[test]
fn push_and_pull_params_and_results() {
    let id = Uuid::parse_str("9E2A0000-0000-4000-8000-000000000001").unwrap();
    let ops = [json!({"opId": "d/1"})];
    assert_eq!(
        push_ops_params("r1", id, &ops),
        json!({"remoteId": "r1", "batchId": "9e2a0000-0000-4000-8000-000000000001", "ops": [{"opId": "d/1"}]})
    );
    assert_eq!(push_ops_result(&json!({"accepted": 3})), Ok(3));
    assert!(push_ops_result(&json!({"accepted": -3})).is_err());

    assert_eq!(
        pull_ops_params("r1", None, 2000),
        json!({"remoteId": "r1", "cursor": null, "limit": 2000})
    );
    assert_eq!(pull_ops_params("r1", Some("b:1"), 5)["cursor"], "b:1");
    let page =
        pull_ops_result(&json!({"ops": [{"a": 1}], "cursor": "b:000418", "more": true})).unwrap();
    assert_eq!(
        (page.ops.len(), page.cursor.as_str(), page.more),
        (1, "b:000418", true)
    );
}

#[test]
fn a_bad_page_is_refused() {
    let page = |cursor: Value| json!({"ops": [], "cursor": cursor, "more": false});
    assert!(pull_ops_result(&page(json!(""))).is_err());
    assert!(pull_ops_result(&page(json!(5))).is_err());
    assert!(pull_ops_result(&page(json!("a\nb"))).is_err());
    assert!(pull_ops_result(&page(json!("é"))).is_err());
    assert!(pull_ops_result(&page(json!("a".repeat(65537)))).is_err());
    assert!(pull_ops_result(&page(json!("a".repeat(65536)))).is_ok());
    assert!(pull_ops_result(&json!({"cursor": "a", "more": false})).is_err());
    assert!(pull_ops_result(&json!({"ops": {}, "cursor": "a", "more": false})).is_err());
    assert!(pull_ops_result(&json!({"ops": [], "cursor": "a"})).is_err());
    assert!(pull_ops_result(&json!(null)).is_err());
}

#[test]
fn has_blobs_keeps_only_what_was_asked() {
    let asked = vec![HASH.to_owned(), "b".repeat(64)];
    let params = has_blobs_params("r1", &asked).unwrap();
    assert_eq!(params["hashes"].as_array().unwrap().len(), 2);
    let present = has_blobs_result(&json!({"present": [HASH, "c".repeat(64), 7]}), &asked).unwrap();
    assert_eq!(present, BTreeSet::from([HASH.to_owned()]));
    assert!(has_blobs_result(&json!({}), &asked).is_err());

    let many = vec![HASH.to_owned(); 1001];
    assert!(has_blobs_params("r1", &many).is_err());
    assert!(has_blobs_params("r1", &many[..1000]).is_ok());
}

#[test]
fn blob_calls_carry_paths_and_sizes() {
    let path = Path::new("/data/up/blob");
    assert_eq!(
        put_blob_params("r1", HASH, 12, path).unwrap(),
        json!({"remoteId": "r1", "hash": HASH, "sizeBytes": 12, "path": "/data/up/blob"})
    );
    assert_eq!(
        get_blob_params("r1", HASH, path).unwrap(),
        json!({"remoteId": "r1", "hash": HASH, "path": "/data/up/blob"})
    );
    assert_eq!(get_blob_result(&json!({"sizeBytes": 9})), Ok(9));
    assert!(get_blob_result(&json!({})).is_err());
    assert!(get_blob_result(&json!({"sizeBytes": -1})).is_err());
}

#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_is_refused() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let path = Path::new(OsStr::from_bytes(&[0x66, 0xff]));
    assert!(put_blob_params("r1", HASH, 1, path).is_err());
    assert!(get_blob_params("r1", HASH, path).is_err());
}
