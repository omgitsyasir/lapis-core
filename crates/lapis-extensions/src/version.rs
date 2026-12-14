//! The `version` method: a provider reports the latest build id of a game. It only reports;
//! nothing is downloaded and no credential, manifest or depot key crosses this line.

use std::collections::HashSet;
use std::path::Path;

use lapis_domain::{CanonicalId, DepotRef, check_branch, check_build_id, is_digit_id};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::wire::{PROTOCOL_VERSION, request_line};

/// The longest stdout line of a `version`.
pub(crate) const MAX_VERSION_LINE: usize = 1024 * 1024;
const MAX_DEPOTS: usize = 256;

/// Which game, and on which branch, to look up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionRequest {
    pub canonical_id: CanonicalId,
    /// `None` is the store's default branch.
    pub branch: Option<String>,
}

/// What a provider says is the newest build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestVersion {
    pub build_id: String,
    pub branch: Option<String>,
    pub depots: Vec<DepotRef>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VersionParams<'a> {
    protocol_version: u32,
    capability: &'a str,
    canonical_id: &'a CanonicalId,
    #[serde(skip_serializing_if = "Option::is_none")]
    branch: Option<&'a str>,
    data_dir: &'a Path,
}

/// The request's line, newline included. Fails on a path that is not UTF-8.
pub(crate) fn version_line(
    capability: &str,
    request: &VersionRequest,
    data_dir: &Path,
) -> Result<Vec<u8>, serde_json::Error> {
    let params = VersionParams {
        protocol_version: PROTOCOL_VERSION,
        capability,
        canonical_id: &request.canonical_id,
        branch: request.branch.as_deref(),
        data_dir,
    };
    request_line("version", &params)
}

/// Reads the result of a `version`. A bad build id refuses the answer; a bad branch or depot
/// is dropped.
pub(crate) fn latest(result: Value) -> Result<LatestVersion, String> {
    let Value::Object(members) = result else {
        return Err("a result is not an object".into());
    };
    let build_id = members
        .get("buildId")
        .and_then(Value::as_str)
        .ok_or_else(|| "'buildId' is not a string".to_owned())
        .and_then(|id| check_build_id(id).map_err(|e| e.to_string()))?;
    let branch = members
        .get("branch")
        .and_then(Value::as_str)
        .and_then(|b| check_branch(Some(b)).ok().flatten());
    Ok(LatestVersion {
        build_id,
        branch,
        depots: depots(members.get("depots")),
    })
}

fn depots(value: Option<&Value>) -> Vec<DepotRef> {
    let Some(Value::Array(list)) = value else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut kept = Vec::new();
    for depot in list.iter().filter_map(depot) {
        if kept.len() == MAX_DEPOTS {
            break;
        }
        if seen.insert(depot.depot_id.clone()) {
            kept.push(depot);
        }
    }
    kept
}

fn depot(item: &Value) -> Option<DepotRef> {
    let item: &Map<String, Value> = item.as_object()?;
    let depot_id = item.get("depotId")?.as_str().filter(|id| is_digit_id(id))?;
    let manifest_id = item
        .get("manifestId")
        .and_then(Value::as_str)
        .filter(|m| is_digit_id(m))
        .map(str::to_owned);
    Some(DepotRef {
        depot_id: depot_id.to_owned(),
        manifest_id,
    })
}

#[cfg(test)]
#[path = "version_tests.rs"]
mod tests;
