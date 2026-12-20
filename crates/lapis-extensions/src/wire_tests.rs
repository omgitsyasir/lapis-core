use std::path::Path;

use lapis_domain::CanonicalId;
use lapis_transfers::ProviderError;
use tokio::io::{AsyncWriteExt, duplex};

use super::*;
use crate::lines::{Line, Lines, Overflow};

async fn lines(max: usize, overflow: Overflow, input: &[u8]) -> Vec<Line> {
    // A tiny pipe, so lines arrive in pieces.
    let (mut writer, reader) = duplex(3);
    let input = input.to_vec();
    let writing = tokio::spawn(async move {
        let _ = writer.write_all(&input).await;
    });
    let mut lines = Lines::new(reader, max, overflow);
    let mut read = Vec::new();
    while let Some(line) = lines.next().await {
        let stop = line == Line::TooLong;
        read.push(line);
        if stop {
            break;
        }
    }
    drop(lines);
    writing.await.unwrap();
    read
}

fn text(line: &str) -> Line {
    Line::Text(line.as_bytes().to_vec())
}

#[tokio::test]
async fn lines_are_split_and_an_unterminated_one_is_dropped() {
    let read = lines(100, Overflow::Refuse, b"first\r\nsecond\n\nhalf").await;
    assert_eq!(read, [text("first"), text("second"), text("")]);
}

#[tokio::test]
async fn an_oversize_line_is_refused() {
    let read = lines(8, Overflow::Refuse, b"12345678\n123456789\n").await;
    assert_eq!(read, [text("12345678"), Line::TooLong]);
    let endless = lines(8, Overflow::Refuse, &[b'x'; 10_000]).await;
    assert_eq!(endless, [Line::TooLong]);
}

#[tokio::test]
async fn a_truncated_line_keeps_its_start_and_the_next_one_is_read() {
    let mut input = vec![b'x'; 10_000];
    input.extend_from_slice(b"\nnext\nlast");
    let read = lines(8, Overflow::Truncate, &input).await;
    assert_eq!(read, [text("xxxxxxxx"), text("next"), text("last")]);
}

/// Whether an `acquire` would not take this line.
fn refused(line: &str) -> bool {
    match parse(line.as_bytes()) {
        Ok(Incoming::Response(Ok(result))) => delivery(result).is_err(),
        read => read.is_err(),
    }
}

fn error_of(line: &str) -> ProviderError {
    match parse(line.as_bytes()).unwrap() {
        Incoming::Response(Err(error)) => error,
        other => panic!("not an error response: {other:?}"),
    }
}

#[test]
fn an_error_response_carries_its_data() {
    let error = error_of(
        r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"no seeds",
            "data":{"code":"torrent.no-seeds","retryable":true,"action":"Wait."}}}"#,
    );
    assert_eq!(error.code, "torrent.no-seeds");
    assert_eq!(error.message, "no seeds");
    assert!(error.retryable);
    assert_eq!(error.action.as_deref(), Some("Wait."));
}

#[test]
fn a_bad_or_missing_code_becomes_the_default() {
    for data in [
        r#"{"code":"Has Spaces"}"#.to_owned(),
        r#"{"code":".dot-first"}"#.to_owned(),
        format!(r#"{{"code":"{}"}}"#, "a".repeat(65)),
        r#"{"code":7,"retryable":"yes"}"#.to_owned(),
        "null".to_owned(),
        "[1]".to_owned(),
    ] {
        let error = error_of(&format!(
            r#"{{"jsonrpc":"2.0","id":1,"error":{{"code":1,"message":"m","data":{data}}}}}"#
        ));
        assert_eq!(error.code, "sidecar.error", "{data}");
        assert!(!error.retryable);
        assert_eq!(error.action, None);
    }
}

#[test]
fn a_valid_code_wins_and_method_not_found_without_one_is_unsupported() {
    let with = |code: i64, data: &str| {
        error_of(&format!(
            r#"{{"jsonrpc":"2.0","id":1,"error":{{"code":{code},"message":"m","data":{data}}}}}"#
        ))
    };
    assert_eq!(with(-32601, "null").code, "sidecar.unsupported");
    assert_eq!(with(-32601, r#"{"code":"Bad Code"}"#).code, UNSUPPORTED);
    assert!(!with(-32601, "null").retryable);
    assert_eq!(with(-32601, r#"{"code":"x.mine"}"#).code, "x.mine");
    assert_eq!(
        with(-32601, r#"{"code":"steam.bad-request"}"#).code,
        "steam.bad-request"
    );
    assert_eq!(with(-32000, r#"{"code":"x.mine"}"#).code, "x.mine");
    assert_eq!(with(-32000, "null").code, "sidecar.error");
    assert_eq!(with(-32602, "null").code, "sidecar.error");
}

#[test]
fn long_texts_are_clipped_on_a_character_boundary() {
    let long = "é".repeat(MAX_TEXT);
    let line = format!(r#"{{"jsonrpc":"2.0","method":"log","params":{{"line":"a{long}"}}}}"#);
    let Ok(Incoming::Log(line)) = parse(line.as_bytes()) else {
        panic!("not a log");
    };
    assert_eq!(line.len(), MAX_TEXT - 1);
}

#[test]
fn an_unknown_notification_is_ignored() {
    let line = br#"{"jsonrpc":"2.0","method":"telemetry","params":[1,2]}"#;
    assert!(matches!(parse(line), Ok(Incoming::Ignored)));
}

#[test]
fn what_breaks_the_protocol_is_refused() {
    let nested = "[".repeat(100_000);
    for line in [
        "",
        "hello",
        "[]",
        &nested,
        r#"{"id":1,"result":{"content":{}}}"#,
        r#"{"jsonrpc":"2.0","id":2,"result":{"content":{}}}"#,
        r#"{"jsonrpc":"2.0","id":"1","result":{"content":{}}}"#,
        r#"{"jsonrpc":"2.0","result":{"content":{}}}"#,
        r#"{"jsonrpc":"2.0","id":1}"#,
        r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
        r#"{"jsonrpc":"2.0","id":1,"result":{"content":{}},"error":{"code":1,"message":""}}"#,
        r#"{"jsonrpc":"2.0","id":1,"result":{"content":{},"expectedTreeHash":"nope"}}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":"acquire"}"#,
        r#"{"jsonrpc":"2.0","method":5}"#,
        r#"{"jsonrpc":"2.0","method":"progress","params":{"bytesDone":-1}}"#,
    ] {
        assert!(refused(line), "{line:.80}");
    }
    assert!(parse(b"\xff\xfe").is_err());
}

#[test]
fn the_request_is_one_line_with_every_param() {
    let id = CanonicalId::steam(70);
    let line = acquire_line(&AcquireParams {
        protocol_version: PROTOCOL_VERSION,
        capability: "acquisition:depot",
        job_id: "job".into(),
        canonical_id: &id,
        title: "Two\nlines",
        staging_dir: Path::new("staging"),
        data_dir: Path::new("data"),
        driver_state: None,
        attempt: 2,
        mode: None,
        existing_install_dir: None,
        installed_version: None,
    })
    .unwrap();
    assert_eq!(line.iter().filter(|b| **b == b'\n').count(), 1);
    assert_eq!(line.last(), Some(&b'\n'));
    let request: serde_json::Value = serde_json::from_slice(&line).unwrap();
    assert_eq!(request["jsonrpc"], "2.0");
    assert_eq!(request["id"], 1);
    assert_eq!(request["method"], "acquire");
    assert_eq!(
        request["params"],
        serde_json::json!({
            "protocolVersion": 1,
            "capability": "acquisition:depot",
            "jobId": "job",
            "canonicalId": "steam:70",
            "title": "Two\nlines",
            "stagingDir": "staging",
            "dataDir": "data",
            "driverState": null,
            "attempt": 2,
        })
    );
}

#[test]
fn a_delta_update_carries_the_existing_install_and_version() {
    use crate::wire::{WireDepotVersion, WireInstalledVersion};
    use lapis_domain::DepotRef;

    let id = CanonicalId::steam(440);
    let version = lapis_domain::GameVersion {
        build_id: Some("15984210".into()),
        branch: Some("public".into()),
        depots: vec![
            DepotRef {
                depot_id: "441".into(),
                manifest_id: Some("8812345678901234567".into()),
            },
            DepotRef {
                depot_id: "442".into(),
                manifest_id: None,
            },
        ],
        ..Default::default()
    };
    let wire_version = WireInstalledVersion {
        build_id: version.build_id.as_deref(),
        branch: version.branch.as_deref(),
        depots: version
            .depots
            .iter()
            .map(|depot| WireDepotVersion {
                depot_id: &depot.depot_id,
                manifest_id: depot.manifest_id.as_deref(),
            })
            .collect(),
    };
    let line = acquire_line(&AcquireParams {
        protocol_version: PROTOCOL_VERSION,
        capability: "acquisition:depot",
        job_id: "job".into(),
        canonical_id: &id,
        title: "Team Fortress 2",
        staging_dir: Path::new("staging"),
        data_dir: Path::new("data"),
        driver_state: None,
        attempt: 2,
        mode: Some("delta"),
        existing_install_dir: Some(Path::new("library/Team Fortress 2")),
        installed_version: Some(wire_version),
    })
    .unwrap();
    let request: serde_json::Value = serde_json::from_slice(&line).unwrap();
    let params = &request["params"];
    assert_eq!(params["mode"], "delta");
    assert_eq!(params["existingInstallDir"], "library/Team Fortress 2");
    assert_eq!(
        params["installedVersion"],
        serde_json::json!({
            "buildId": "15984210",
            "branch": "public",
            "depots": [
                { "depotId": "441", "manifestId": "8812345678901234567" },
                { "depotId": "442" }
            ],
        })
    );
}

fn content_of(content: &str) -> lapis_domain::DeliveredContent {
    let line = format!(r#"{{"jsonrpc":"2.0","id":1,"result":{{"content":{content}}}}}"#);
    match parse(line.as_bytes()).unwrap() {
        Incoming::Response(Ok(result)) => delivery(result).unwrap().content,
        other => panic!("not a result: {other:?}"),
    }
}

#[test]
fn bad_optional_members_do_not_lose_the_delivery() {
    let content = content_of(
        r#"{"version":{"buildId":9},"actions":[
            {"name":"A","executable":"a.exe","kind":"launcher","arch":"riscv",
             "requiresDlc":"nope"},
            {"name":"B","kind":{"tool":null},"arch":7,"requiresDlc":7},
            {"name":"C","kind":null,"arch":null,"requiresDlc":null}]}"#,
    );
    assert_eq!(content.version, None);
    let kinds: Vec<_> = content.actions.iter().map(|a| a.kind).collect();
    let other = lapis_domain::ActionKind::Other;
    assert_eq!(kinds, [other, other, lapis_domain::ActionKind::Game]);
    assert_eq!(content.actions[0].executable, "a.exe");
    let cleared = |a: &lapis_domain::LaunchAction| a.arch.is_none() && a.requires_dlc.is_none();
    assert!(content.actions.iter().all(cleared));
    for version in ["\"1.0\"", "[]", "null"] {
        let content = content_of(&format!(r#"{{"version":{version}}}"#));
        assert_eq!(content.version, None, "{version}");
    }

    // A save path is read strictly: dropping a bad member could widen it.
    for member in [
        r#""include":"*.sav""#,
        r#""recursive":"yes""#,
        r#""store":7"#,
    ] {
        let line = format!(
            r#"{{"jsonrpc":"2.0","id":1,"result":{{"content":{{"savePaths":[{{{member}}}]}}}}}}"#
        );
        assert!(refused(&line), "{member}");
    }
}

#[test]
fn a_version_and_the_newer_action_members_are_optional() {
    let old = content_of(r#"{"actions":[{"name":"Play","executable":"a.exe"}]}"#);
    assert_eq!(old.version, None);
    assert_eq!(
        old.actions,
        [lapis_domain::LaunchAction {
            name: "Play".into(),
            executable: "a.exe".into(),
            ..Default::default()
        }]
    );

    let new = content_of(
        r#"{"version":{"buildId":"9","branch":"beta","updatedAt":"2026-01-02T03:04:05Z"},
            "actions":[{"name":"Server","executable":"s.exe","id":"srv","kind":"server",
            "arch":"x64","branch":"beta","requiresDlc":"steam:71"}]}"#,
    );
    let version = new.version.unwrap();
    assert_eq!(version.build_id.as_deref(), Some("9"));
    assert_eq!(version.branch.as_deref(), Some("beta"));
    assert!(version.updated_at.is_some());
    let action = &new.actions[0];
    assert_eq!(action.id, "srv");
    assert_eq!(action.kind, lapis_domain::ActionKind::Server);
    assert_eq!(action.arch, Some(lapis_domain::Arch::X64));
    assert_eq!(action.requires_dlc, Some(CanonicalId::steam(71)));
}
