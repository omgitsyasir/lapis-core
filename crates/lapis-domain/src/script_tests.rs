use super::*;

#[test]
fn old_json_keeps_working() {
    let hook: ScriptHook = serde_json::from_str(r#"{"path":"a.ps1","timeoutSeconds":5}"#).unwrap();
    assert!(hook.run_global);
    assert_eq!((hook.script, hook.shell), (None, None));
    assert_eq!(hook.timeout_seconds, Some(5));
}

#[test]
fn new_fields_use_documented_names() {
    let json = r#"{"script":"echo","shell":"powershell","runGlobal":false}"#;
    let hook: ScriptHook = serde_json::from_str(json).unwrap();
    assert_eq!(hook.shell, Some(ScriptShell::Powershell));
    assert!(!hook.run_global && hook.is_inline());
    let value = serde_json::to_value(ScriptHook::inline("x", ScriptShell::Cmd)).unwrap();
    assert_eq!(value["shell"], "cmd");
    assert_eq!(value["script"], "x");
    assert_eq!(value["runGlobal"], true);
}

#[test]
fn emptiness() {
    assert!(ScriptHook::default().is_empty());
    assert!(ScriptHook::inline("  \n", ScriptShell::Sh).is_empty());
    assert!(!ScriptHook::new("a").is_empty());
}

#[test]
fn check_refuses_and_accepts() {
    let mut both = ScriptHook::new("a.ps1");
    both.script = Some("echo".into());
    assert_eq!(both.check(Os::Windows), Err(ScriptError::Both));

    let big = ScriptHook::inline("x".repeat(MAX_SCRIPT_BYTES + 1), ScriptShell::Powershell);
    assert_eq!(big.check(Os::Linux), Err(ScriptError::TooLarge));
    let max = ScriptHook::inline("x".repeat(MAX_SCRIPT_BYTES), ScriptShell::Powershell);
    assert_eq!(max.check(Os::Linux), Ok(()));

    let nul = ScriptHook::inline("a\0b", ScriptShell::Sh);
    assert_eq!(nul.check(Os::Linux), Err(ScriptError::NulByte));

    let mut t = ScriptHook::new("a");
    for (secs, ok) in [(0, false), (1, true), (600, true), (601, false)] {
        t.timeout_seconds = Some(secs);
        assert_eq!(t.check(Os::Linux).is_ok(), ok, "{secs}");
    }

    let cmd = ScriptHook::inline("dir", ScriptShell::Cmd);
    assert!(matches!(
        cmd.check(Os::Linux),
        Err(ScriptError::Shell { .. })
    ));
    assert!(matches!(
        cmd.check(Os::Macos),
        Err(ScriptError::Shell { .. })
    ));
    assert_eq!(cmd.check(Os::Windows), Ok(()));
    let sh = ScriptHook::inline("ls", ScriptShell::Sh);
    assert!(sh.check(Os::Windows).is_err());
    assert_eq!(sh.check(Os::Linux), Ok(()));
    let mut ps = ScriptHook::inline("ls", ScriptShell::Powershell);
    for os in [Os::Windows, Os::Linux, Os::Macos] {
        assert_eq!(ps.check(os), Ok(()));
    }
    ps.shell = None;
    assert_eq!(ps.check(Os::Windows), Ok(()));
}

#[test]
fn game_scripts_check_every_present_hook() {
    let scripts = GameScripts {
        post_exit: Some(ScriptHook::inline("dir", ScriptShell::Cmd)),
        ..Default::default()
    };
    assert!(scripts.check(Os::Linux).is_err());
    assert!(scripts.check(Os::Windows).is_ok());
    assert!(scripts.hook(ScriptHookKind::PostExit).is_some());
    assert!(scripts.hook(ScriptHookKind::PreLaunch).is_none());
}

#[test]
fn settings_and_emulator_saves() {
    assert!(!ScriptsSettings::default().enabled);
    assert_eq!(
        serde_json::to_string(&EmulatorSaves::PerGame).unwrap(),
        "\"perGame\""
    );
    assert_eq!(
        serde_json::to_string(&EmulatorSaves::Shared).unwrap(),
        "\"shared\""
    );
    assert_eq!(EmulatorSaves::default(), EmulatorSaves::PerGame);
    let hook = serde_json::to_string(&ScriptHookKind::PreLaunch).unwrap();
    assert_eq!(hook, "\"preLaunch\"");
}
