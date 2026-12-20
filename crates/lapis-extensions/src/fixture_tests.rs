//! Every fixture of `protocol/v1/fixtures/sidecar/`: what the host sends is what its own
//! builders write for those params, and what the sidecar sends reads.

use std::fs;
use std::path::{Path, PathBuf};

use lapis_domain::CanonicalId;
use serde_json::Value;

use crate::describe::{DescribeRequest, describe_line, description};
use crate::prepare::{PrepareRequest, prepare_line, prepared_files};
use crate::presence_wire::{PresenceTextRequest, presence_line, read_presence};
use crate::search::{
    DiscoverMode, DiscoverRequest, SearchRequest, candidates, discover_line, search_line,
    tag_groups,
};
use crate::version::{VersionRequest, latest, version_line};
use crate::wire::{AcquireParams, CANCEL_LINE, Incoming, acquire_line, delivery, parse};

pub(crate) fn fixtures() -> Vec<(String, Value)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../protocol/v1/fixtures/sidecar");
    let mut all = Vec::new();
    for method in fs::read_dir(dir).unwrap() {
        let method = method.unwrap().path();
        for file in fs::read_dir(&method).unwrap() {
            let file = file.unwrap().path();
            let name = format!(
                "{}/{}",
                method.file_name().unwrap().to_string_lossy(),
                file.file_name().unwrap().to_string_lossy()
            );
            let fixture = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
            all.push((name, fixture));
        }
    }
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

fn text<'a>(params: &'a Value, member: &str) -> &'a str {
    params[member]
        .as_str()
        .unwrap_or_else(|| panic!("{member}"))
}

fn id(params: &Value) -> CanonicalId {
    CanonicalId::parse(text(params, "canonicalId")).unwrap()
}

/// What the host's own builder writes for the params of `sent`.
fn built(sent: &Value) -> Vec<u8> {
    let params = &sent["params"];
    let capability = || text(params, "capability");
    let data_dir = || Path::new(text(params, "dataDir"));
    let line = match sent["method"].as_str().unwrap() {
        "cancel" => return CANCEL_LINE.to_vec(),
        "acquire" => {
            let canonical_id = id(params);
            acquire_line(&AcquireParams {
                protocol_version: 1,
                capability: capability(),
                job_id: text(params, "jobId").to_owned(),
                canonical_id: &canonical_id,
                title: text(params, "title"),
                staging_dir: Path::new(text(params, "stagingDir")),
                data_dir: data_dir(),
                driver_state: params["driverState"].as_str(),
                attempt: u32::try_from(params["attempt"].as_u64().unwrap()).unwrap(),
                mode: None,
                existing_install_dir: None,
                installed_version: None,
            })
        }
        "describe" => {
            let request = DescribeRequest {
                canonical_id: id(params),
                title: text(params, "title").to_owned(),
                language: text(params, "language").to_owned(),
                staging_dir: PathBuf::from(text(params, "stagingDir")),
            };
            describe_line(capability(), &request, data_dir())
        }
        "search" => {
            let request = SearchRequest {
                query: text(params, "query").to_owned(),
                limit: u32::try_from(params["limit"].as_u64().unwrap()).unwrap(),
                language: text(params, "language").to_owned(),
            };
            search_line(capability(), &request, data_dir())
        }
        "discover" => {
            let mode = match text(params, "mode") {
                "tags" => DiscoverMode::Tags,
                _ => DiscoverMode::ByTag {
                    tag_id: text(params, "tagId").to_owned(),
                    limit: u32::try_from(params["limit"].as_u64().unwrap()).unwrap(),
                },
            };
            let language = text(params, "language").to_owned();
            discover_line(
                capability(),
                &DiscoverRequest { mode, language },
                data_dir(),
            )
        }
        "presenceText" => {
            let request = PresenceTextRequest {
                external_id: text(params, "externalId").to_owned(),
                language: text(params, "language").to_owned(),
            };
            presence_line(capability(), &request, data_dir())
        }
        "prepare" => {
            let request: PrepareRequest = serde_json::from_value(params.clone()).unwrap();
            prepare_line(&request, data_dir())
        }
        "version" => {
            let request = VersionRequest {
                canonical_id: id(params),
                branch: params["branch"].as_str().map(str::to_owned),
            };
            version_line(capability(), &request, data_dir())
        }
        other => panic!("no builder for {other}"),
    };
    line.unwrap()
}

/// Reads a result as the host does for the request it answers.
fn read_result(request: &Value, result: Value) -> Result<(), String> {
    match request["method"].as_str().unwrap() {
        "acquire" => delivery(result).map(drop),
        "describe" => description(result).map(drop),
        "search" => candidates(result).map(drop),
        "discover" if request["params"]["mode"] == "tags" => tag_groups(result).map(drop),
        "discover" => candidates(result).map(drop),
        "version" => latest(result).map(drop),
        "presenceText" => {
            assert!(read_presence(&result).max_age_seconds <= 7 * 86_400);
            Ok(())
        }
        "prepare" => {
            let expected = result["files"].clone();
            let files = prepared_files(result)?;
            assert_eq!(serde_json::to_value(files).unwrap(), expected);
            Ok(())
        }
        other => Err(format!("no result for {other}")),
    }
}

#[test]
fn every_sidecar_fixture_is_what_the_host_writes_and_reads() {
    let all = fixtures();
    let methods = [
        "acquire",
        "cancel",
        "describe",
        "discover",
        "prepare",
        "presenceText",
        "search",
        "version",
    ];
    for method in methods {
        assert!(
            all.iter().any(|(name, _)| name.starts_with(method)),
            "{method}"
        );
    }
    for (name, fixture) in all {
        assert!(fixture["description"].is_string(), "{name}");
        assert_eq!(fixture["direction"], "host-sidecar", "{name}");
        // So have those of `Service` sidecars.
        if crate::service_fixture_tests::handles(&name) {
            crate::service_fixture_tests::check(&name, &fixture);
            continue;
        }
        // The long-lived exchanges of `Remote` sidecars have their own readers.
        if crate::remote_fixture_tests::handles(&name) {
            crate::remote_fixture_tests::check(&name, &fixture);
            continue;
        }
        let mut request = Value::Null;
        for (n, step) in fixture["exchange"].as_array().unwrap().iter().enumerate() {
            let what = format!("{name} step {n}");
            if let Some(sent) = step.get("send") {
                let written: Value = serde_json::from_slice(&built(sent)).unwrap();
                assert_eq!(&written, sent, "{what}");
                if sent.get("id").is_some() {
                    request = sent.clone();
                }
            } else if let Some(expected) = step.get("expect") {
                let incoming = parse(expected.to_string().as_bytes());
                match incoming.unwrap_or_else(|e| panic!("{what}: {e}")) {
                    Incoming::Response(Ok(result)) => read_result(&request, result).unwrap(),
                    Incoming::Response(Err(error)) => {
                        let error_data = &expected["error"]["data"]["code"];
                        let want = match expected["error"]["code"].as_i64() {
                            _ if error_data.is_string() => error_data.as_str().unwrap(),
                            Some(-32601) => "sidecar.unsupported",
                            _ => "sidecar.error",
                        };
                        assert_eq!(error.code, want, "{what}");
                    }
                    Incoming::Ignored => panic!("{what}: an unknown notification"),
                    Incoming::Progress(_) | Incoming::Log(_) | Incoming::DriverState(_) => {}
                }
            } else {
                panic!("{what}: a sidecar exchange has no expectClosed");
            }
        }
    }
}
