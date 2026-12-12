use chrono::TimeZone;

use super::*;
use crate::{LaunchAction, Os, SavePathRule};

fn at(second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, second).unwrap()
}

fn job() -> TransferJob {
    TransferJob::new(TransferKind::Depot, GameSourceKind::Depot, "Game", at(0))
}

#[test]
fn attempts_count_starts_not_resumes_from_pause() {
    let mut job = job();
    job.transition_to(TransferState::Running, at(1)).unwrap();
    job.transition_to(TransferState::Paused, at(2)).unwrap();
    job.transition_to(TransferState::Running, at(3)).unwrap();
    assert_eq!((job.attempt, job.started_at), (1, Some(at(1))));

    job.transition_to(TransferState::Failed, at(4)).unwrap();
    assert_eq!(job.ended_at, Some(at(4)));
    assert!(job.can_resume());

    job.transition_to(TransferState::Queued, at(5)).unwrap();
    job.transition_to(TransferState::Running, at(6)).unwrap();
    assert_eq!((job.attempt, job.ended_at), (2, None));
}

#[test]
fn a_non_retryable_failure_cannot_resume() {
    let mut job = job();
    job.transition_to(TransferState::Failed, at(1)).unwrap();
    job.error = Some(TransferError {
        code: "folder.empty".into(),
        message: "nothing arrived".into(),
        retryable: false,
        action: None,
    });
    assert!(!job.can_resume());
}

#[test]
fn progress_and_eta_need_a_known_size() {
    let mut job = job();
    assert_eq!(job.progress(), None);

    job.bytes_total = Some(200);
    job.bytes_done = 50;
    job.bytes_per_second = Some(50.0);
    assert_eq!(job.progress(), Some(0.25));
    assert_eq!(job.estimated_seconds_remaining(), Some(3.0));

    job.bytes_done = 300;
    assert_eq!(job.progress(), Some(1.0));
    assert_eq!(job.estimated_seconds_remaining(), None);
}

#[test]
fn round_trips_through_json() {
    let mut job = job();
    job.canonical_id = Some(CanonicalId::steam(70));
    job.previous_game_state = Some(GameState::Installed);
    job.steps = vec![TransferStep {
        name: "Downloading".into(),
        state: TransferState::Completed,
        progress: Some(1.0),
    }];

    let json = serde_json::to_string(&job).unwrap();
    let back: TransferJob = serde_json::from_str(&json).unwrap();

    assert_eq!(back, job);
    assert!(back.download_completed());
}

#[test]
fn resuming_through_the_queue_from_pause_keeps_the_attempt() {
    let mut job = job();
    job.transition_to(TransferState::Running, at(1)).unwrap();
    job.transition_to(TransferState::Paused, at(2)).unwrap();
    job.transition_to(TransferState::Queued, at(3)).unwrap();
    job.transition_to(TransferState::Running, at(4)).unwrap();

    assert_eq!((job.attempt, job.started_at), (1, Some(at(1))));
}

/// Written by 0.1.0-beta.1: no `version`, and none of the members actions and save paths
/// gained since.
#[test]
fn a_beta_1_job_document_still_parses() {
    let document = r#"{
        "id":"6f1c2b9e-6f0a-4d2e-9a57-0d9b8a1f2c3d","kind":"Depot","state":"Interrupted",
        "canonicalId":"steam:70","gameId":null,"title":"Game","sourceKind":"Depot",
        "driverKey":"depot","sourceLabel":null,"destination":"C:/games/g","steps":[],
        "bytesDone":10,"bytesTotal":20,"bytesPerSecond":null,"logTail":[],"error":null,
        "driverState":null,"expectedTreeHash":null,
        "delivered":{
            "actions":[{"name":"Play","executable":"a.exe","arguments":[],"workingDir":null,
                "isPrimary":true,"os":[],"runtime":"native","env":{}}],
            "roms":[],
            "savePaths":[{"path":"%APPDATA%/g","kind":"File","os":["windows"],
                "workingDir":null,"isRegex":false}]},
        "pendingCommit":null,"recordCreated":true,"previousGameState":null,"attempt":1,
        "createdAt":"2026-01-01T00:00:00Z","startedAt":"2026-01-01T00:00:01Z",
        "endedAt":null,"updatedAt":"2026-01-01T00:00:02Z"}"#;

    let job: TransferJob = serde_json::from_str(document).unwrap();
    let delivered = job.delivered.unwrap();

    assert_eq!(delivered.version, None);
    assert_eq!(delivered.actions, [LaunchAction::primary("Play", "a.exe")]);
    assert_eq!(
        delivered.save_paths,
        [SavePathRule::file("%APPDATA%/g", vec![Os::Windows])]
    );
}
