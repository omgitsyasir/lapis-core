//! Every message of `protocol/v1/fixtures/ipc/` reads into its typed shape and writes back the
//! same JSON. A request answered with `-32602` must fail the stateless checks.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::*;

fn fixtures() -> Vec<(String, Value)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../protocol/v1/fixtures/ipc");
    let mut all: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .map(|path| {
            let text = fs::read_to_string(&path).unwrap();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, serde_json::from_str(&text).unwrap())
        })
        .collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(all.len() >= 30, "{}", all.len());
    all
}

/// Read as `T`, written back as the same JSON.
fn round_trip<T: Serialize + DeserializeOwned>(value: &Value, what: &str) -> T {
    let typed: T = serde_json::from_value(value.clone()).unwrap_or_else(|e| panic!("{what}: {e}"));
    let written = serde_json::to_value(&typed).unwrap();
    assert_eq!(&written, value, "{what}");
    typed
}

fn checked<T: DeserializeOwned + Validate>(params: &Value) -> Result<T, String> {
    let mut typed: T = serde_json::from_value(params.clone()).map_err(|e| e.to_string())?;
    typed.validate().map_err(|e| e.to_string())?;
    Ok(typed)
}

/// Whether the params pass, and when they do, that they round-trip.
fn params_pass(method: Method, params: &Value, what: &str) -> bool {
    fn pass<T: Serialize + DeserializeOwned + Validate>(params: &Value, what: &str) -> bool {
        let passed = checked::<T>(params).is_ok();
        if passed {
            round_trip::<T>(params, what);
        }
        passed
    }
    match method {
        Method::Hello => pass::<HelloParams>(params, what),
        Method::UserIdentity => pass::<UserIdentityParams>(params, what),
        Method::AchievementUnlocked => pass::<AchievementUnlockedParams>(params, what),
        Method::RichPresence => pass::<RichPresenceParams>(params, what),
        Method::SaveFlush | Method::SuspendRequest => pass::<PlatformParams>(params, what),
        Method::StatsUpdated => pass::<StatsUpdatedParams>(params, what),
        Method::SessionInfo | Method::AchievementSummary => pass::<EmptyParams>(params, what),
        Method::TakeSnapshot => pass::<TakeSnapshotParams>(params, what),
        Method::SetRunAttribute => pass::<SetRunAttributeParams>(params, what),
    }
}

fn result(method: Method, result: &Value, what: &str) {
    match method {
        Method::Hello => {
            round_trip::<HelloResult>(result, what);
        }
        Method::AchievementUnlocked => {
            round_trip::<AchievementUnlockedResult>(result, what);
        }
        Method::SaveFlush | Method::TakeSnapshot => {
            let scheduled = round_trip::<ScheduledResult>(result, what);
            assert!(scheduled.scheduled, "{what}");
        }
        Method::SessionInfo => {
            round_trip::<SessionInfoResult>(result, what);
        }
        Method::SetRunAttribute => {
            round_trip::<SetRunAttributeResult>(result, what);
        }
        Method::AchievementSummary => {
            let summary = round_trip::<AchievementSummaryResult>(result, what);
            assert!(summary.recent.len() <= MAX_RECENT, "{what}");
            assert!(summary.in_progress.len() <= MAX_IN_PROGRESS, "{what}");
        }
        Method::UserIdentity
        | Method::RichPresence
        | Method::SuspendRequest
        | Method::StatsUpdated => {
            round_trip::<EmptyResult>(result, what);
        }
    }
}

/// The requests of one exchange by id, then each answer against its request.
fn exchange(name: &str, steps: &[Value]) {
    let mut asked: HashMap<String, (Method, bool)> = HashMap::new();
    for (n, step) in steps.iter().enumerate() {
        let what = format!("{name} step {n}");
        if let Some(sent) = step.get("send") {
            let malformed = !sent.is_object() || sent.get("method").is_none();
            if malformed {
                // Only to see the engine refuse it as not a request.
                let code = &steps[n + 1]["expect"]["error"]["code"];
                assert!(*code == PARSE_ERROR || *code == INVALID_REQUEST, "{what}");
                continue;
            }
            let request = round_trip::<Request<Value>>(sent, &what);
            let Some(method) = Method::from_name(&request.method) else {
                continue;
            };
            let params = request
                .params
                .unwrap_or_else(|| Value::Object(Default::default()));
            let passed = params_pass(method, &params, &what);
            if let Some(id) = request.id {
                asked.insert(id.to_string(), (method, passed));
            }
        } else if let Some(expected) = step.get("expect") {
            if expected.get("id").is_none() {
                let told = round_trip::<Notification<Value>>(expected, &what);
                let method = NotificationMethod::from_name(&told.method).expect(&what);
                match method {
                    NotificationMethod::AchievementUnlocked => {
                        {
                            round_trip::<AchievementUnlockedNotice>(&told.params, &what);
                        };
                    }
                    NotificationMethod::SyncStateChanged => {
                        let mut notice = round_trip::<SyncStateChangedNotice>(&told.params, &what);
                        notice.validate().expect(&what);
                    }
                    NotificationMethod::ConflictDetected => {
                        let mut notice = round_trip::<ConflictDetectedNotice>(&told.params, &what);
                        notice.validate().expect(&what);
                    }
                    NotificationMethod::RunAttributesChanged => {
                        round_trip::<RunAttributesChangedNotice>(&told.params, &what);
                    }
                    NotificationMethod::FriendPresenceChanged => {
                        let mut notice =
                            round_trip::<FriendPresenceChangedNotice>(&told.params, &what);
                        notice.validate().expect(&what);
                    }
                    NotificationMethod::FriendRequestReceived => {
                        let mut notice =
                            round_trip::<FriendRequestReceivedNotice>(&told.params, &what);
                        notice.validate().expect(&what);
                    }
                    NotificationMethod::Suspended | NotificationMethod::Resumed => {
                        round_trip::<EmptyParams>(&told.params, &what);
                    }
                }
                continue;
            }
            let response = round_trip::<Response<Value>>(expected, &what);
            let request = asked.get(&response.id.to_string()).copied();
            match (response.result, response.error) {
                (Some(answer), None) => {
                    let (method, passed) = request.expect(&what);
                    assert!(passed, "{what}: answered, but the params fail the checks");
                    result(method, &answer, &what);
                }
                (None, Some(error)) => {
                    if error.code == INVALID_PARAMS_CODE {
                        let (_, passed) = request.expect(&what);
                        assert!(!passed, "{what}: -32602, but the params pass the checks");
                    }
                    if error.code == REFUSED {
                        let data = error.data.expect(&what);
                        assert_eq!(error.message, data.code, "{what}");
                    }
                }
                _ => panic!("{what}: a result or an error"),
            }
        } else {
            assert_eq!(step, &serde_json::json!({"expectClosed": true}), "{what}");
        }
    }
}

#[test]
fn every_ipc_fixture_reads_and_writes_back_the_same() {
    for (name, fixture) in fixtures() {
        assert!(fixture["description"].is_string(), "{name}");
        assert_eq!(fixture["direction"], "game-engine", "{name}");
        let steps = fixture["exchange"].as_array().expect(&name);
        exchange(&name, steps);
        hello_results_name_minor_four(&name, steps);
    }
}

#[test]
fn every_method_and_notification_has_a_fixture() {
    let all = fixtures();
    let text: String = all.iter().map(|(_, f)| f.to_string()).collect();
    for method in Method::ALL {
        let named = format!("\"method\":\"{}\"", method.as_str());
        assert!(text.contains(&named), "{named}");
    }
    for told in NotificationMethod::ALL {
        let named = format!("\"method\":\"{}\"", told.as_str());
        assert!(text.contains(&named), "{named}");
    }
}

/// Every `hello` answer says the engine is of minor 4.
fn hello_results_name_minor_four(name: &str, steps: &[Value]) {
    for step in steps {
        let answer = &step["expect"]["result"];
        if answer.get("protocolVersion").is_some() {
            assert_eq!(answer["protocolMinor"], PROTOCOL_MINOR, "{name}");
        }
    }
}
