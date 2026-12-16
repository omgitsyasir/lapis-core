use lapis_extensions::DaemonReason;

use super::*;

#[test]
fn only_a_protocol_mismatch_and_a_crash_loop_have_codes() {
    let mismatch = DaemonReason::ProtocolMismatch { found: 2 };
    assert_eq!(reason_code(&mismatch), Some(PROTOCOL_MISMATCH));
    let looped = DaemonReason::CrashLoop("exited: 1".into());
    assert_eq!(reason_code(&looped), Some(CRASH_LOOP));
    assert_eq!(reason_code(&DaemonReason::Exited("x".into())), None);
}

#[test]
fn an_invalid_config_names_its_paths() {
    let error = EngineError::invalid_remote_config(vec!["/bucket".into()], "no");
    assert_eq!(error.code, "sync.invalidRemoteConfig");
    assert_eq!(error.data, Some(json!({"paths": ["/bucket"]})));
}
