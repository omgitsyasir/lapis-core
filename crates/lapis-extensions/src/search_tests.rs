use std::path::Path;

use lapis_transfers::{CancelSignal, ProgressReporter, ProviderError};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use super::*;
use crate::SidecarConfig;
use crate::session::drive_as;
use crate::test_support::fake_sidecar;

const MIB: usize = 1024 * 1024;

/// Runs a search-shaped operation against a sidecar that answers `result`.
async fn answer(result: String) -> Result<Items, ProviderError> {
    let (process, mut remote) = fake_sidecar();
    let (_cancel, signal) = CancelSignal::new();
    let task = tokio::spawn(drive_as(
        Box::new(process),
        b"{\"id\":1,\"method\":\"search\"}\n".to_vec(),
        SidecarConfig::default(),
        ProgressReporter::default(),
        signal,
        MAX_SEARCH_LINE,
        candidates,
    ));
    remote.read().await.unwrap();
    let line = format!(r#"{{"jsonrpc":"2.0","id":1,"result":{result}}}"#) + "\n";
    // The host stops reading a line that is too long, so the write may fail.
    let _ = remote.stdout.write_all(line.as_bytes()).await;
    remote.exit.send_replace(true);
    task.await.unwrap()
}

fn sent(line: &[u8]) -> Value {
    assert_eq!(line.iter().filter(|b| **b == b'\n').count(), 1);
    assert_eq!(line.last(), Some(&b'\n'));
    serde_json::from_slice(line).unwrap()
}

#[test]
fn the_search_request_is_one_line_with_every_param() {
    let request = SearchRequest {
        query: "half\nlife".into(),
        limit: 20,
        language: "pt-BR".into(),
    };
    let line = sent(&search_line("metadata:steam", &request, Path::new("data")).unwrap());
    assert_eq!(line["method"], "search");
    assert_eq!(line["id"], 1);
    assert_eq!(
        line["params"],
        json!({
            "protocolVersion": 1,
            "capability": "metadata:steam",
            "query": "half\nlife",
            "limit": 20,
            "language": "pt-BR",
            "dataDir": "data",
        })
    );
}

#[test]
fn the_search_limit_is_clamped() {
    for (asked, sent_limit) in [(0, 1), (1, 1), (50, 50), (51, 50), (u32::MAX, 50)] {
        let request = SearchRequest {
            query: "q".into(),
            limit: asked,
            language: "en".into(),
        };
        let line = sent(&search_line("metadata:steam", &request, Path::new("d")).unwrap());
        assert_eq!(line["params"]["limit"], sent_limit);
    }
}

#[test]
fn the_discover_request_has_a_mode_and_a_tag_only_by_tag() {
    let line = |mode| {
        let request = DiscoverRequest {
            mode,
            language: "en".into(),
        };
        sent(&discover_line("metadata:steam", &request, Path::new("data")).unwrap())
    };
    let tags = line(DiscoverMode::Tags);
    assert_eq!(tags["method"], "discover");
    assert_eq!(tags["id"], 1);
    assert_eq!(
        tags["params"],
        json!({
            "protocolVersion": 1,
            "capability": "metadata:steam",
            "mode": "tags",
            "language": "en",
            "dataDir": "data",
        })
    );
    let by_tag = line(DiscoverMode::ByTag {
        tag_id: "genre:rpg".into(),
        limit: 999,
    });
    assert_eq!(
        by_tag["params"],
        json!({
            "protocolVersion": 1,
            "capability": "metadata:steam",
            "mode": "byTag",
            "tagId": "genre:rpg",
            "limit": 50,
            "language": "en",
            "dataDir": "data",
        })
    );
    let low = line(DiscoverMode::ByTag {
        tag_id: "t".into(),
        limit: 0,
    });
    assert_eq!(low["params"]["limit"], 1);
}

#[test]
fn only_the_shape_of_a_result_is_checked() {
    let read = candidates(json!({"candidates": [{"canonicalId": 7}, {}], "extra": 1})).unwrap();
    assert_eq!(read.len(), 2, "a bad item is left for the check");
    assert_eq!(tag_groups(json!({"groups": []})).unwrap().len(), 0);

    for broken in [
        json!([]),
        json!("x"),
        json!({}),
        json!({"candidates": {}}),
        json!({"candidates": [1]}),
        json!({"candidates": [{}, null]}),
        json!({"groups": []}),
    ] {
        assert!(candidates(broken.clone()).is_err(), "{broken}");
    }
    for broken in [
        json!({"candidates": []}),
        json!({"groups": {}}),
        json!({"groups": ["a"]}),
    ] {
        assert!(tag_groups(broken.clone()).is_err(), "{broken}");
    }
}

#[test]
fn an_unknown_tag_kind_reads_as_other() {
    let kind = |text: &str| serde_json::from_value::<TagKind>(json!(text)).unwrap();
    assert_eq!(kind("mood"), TagKind::Mood);
    assert_eq!(kind("genre"), TagKind::Genre);
    assert_eq!(kind("other"), TagKind::Other);
    assert_eq!(kind("platform"), TagKind::Other);
}

#[tokio::test]
async fn a_result_is_read_up_to_the_line_limit() {
    let result = |bytes: usize| {
        let text = "x".repeat(bytes);
        format!(r#"{{"candidates":[{{"title":"{text}"}}]}}"#)
    };
    let read = answer(result(3 * MIB)).await.unwrap();
    assert_eq!(read.len(), 1);

    let error = answer(result(8 * MIB)).await.unwrap_err();
    assert_eq!(error.code, "sidecar.protocol");
    assert!(error.message.contains("8 MiB"), "{}", error.message);
}

#[tokio::test]
async fn a_result_of_the_wrong_shape_breaks_the_protocol() {
    for result in ["[]", r#"{"candidates":7}"#, r#"{"candidates":[1]}"#, "{}"] {
        let error = answer(result.into()).await.unwrap_err();
        assert_eq!(error.code, "sidecar.protocol", "{result}");
        assert!(!error.retryable);
    }
}
