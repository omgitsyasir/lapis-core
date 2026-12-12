use std::fs;

use lapis_domain::ScriptHook;

use super::*;
use crate::Compat;
use crate::scripts::script_spec;

const AWKWARD: [&str; 3] = ["two words", "a \"quoted\" one", "x & del *"];

fn installed() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("bin")).unwrap();
    fs::write(dir.path().join("bin/My Game.exe"), "MZ").unwrap();
    dir
}

#[test]
fn launch_arguments_are_passed_through_unsplit() {
    let dir = installed();
    let mut action = LaunchAction::primary("Play", "./bin/My Game.exe");
    action.arguments = AWKWARD.map(str::to_owned).to_vec();
    action.working_dir = Some("bin/".to_owned());
    let request = LaunchRequest {
        extra_args: vec!["last one".to_owned()],
        ..Default::default()
    };

    let command = action_command(&action, &request, dir.path()).unwrap();

    assert_eq!(
        command.spec.args,
        ["two words", "a \"quoted\" one", "x & del *", "last one"]
    );
    assert_eq!(command.spec.working_dir, dir.path().join("bin"));
    assert_eq!(
        Path::new(&command.spec.program),
        dir.path().join("bin/My Game.exe")
    );

    let mut hook = ScriptHook::new("hooks/a b.ps1");
    hook.arguments = AWKWARD.map(str::to_owned).to_vec();
    let spec = script_spec(&hook, dir.path()).unwrap();
    assert_eq!(spec.program, "pwsh");
    assert_eq!(
        spec.args[..4],
        ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]
    );
    assert_eq!(spec.args[5..], AWKWARD);
}

#[test]
fn wine_actions_need_a_runner_and_get_the_prefix() {
    let dir = installed();
    let mut action = LaunchAction::primary("Play", "bin/My Game.exe");
    action.arguments = vec!["-windowed".to_owned()];
    action.env.insert("A".into(), "action".into());
    action.env.insert("B".into(), "action".into());
    action.env.insert("WINEPREFIX".into(), "action".into());
    let mut request = LaunchRequest::default();

    for (runtime, variable) in [
        (Runtime::Wine, "WINEPREFIX"),
        (Runtime::Proton, "STEAM_COMPAT_DATA_PATH"),
    ] {
        action.runtime = runtime;
        request.compat = None;
        assert!(matches!(
            action_command(&action, &request, dir.path()),
            Err(LaunchError::RunnerRequired)
        ));

        request.compat = Some(Compat {
            program: "runner".to_owned(),
            args: vec!["run".to_owned()],
            env: [("B".to_owned(), "compat".to_owned())].into(),
            prefix: PrefixTarget::proton("/prefix"),
        });
        let command = action_command(&action, &request, dir.path()).unwrap();

        let spec = command.spec;
        assert_eq!(spec.program, "runner");
        assert_eq!(spec.args[0], "run");
        assert_eq!(Path::new(&spec.args[1]), dir.path().join("bin/My Game.exe"));
        assert_eq!(spec.args[2..], ["-windowed"]);
        assert_eq!(spec.env["A"], "action");
        assert_eq!(spec.env["B"], "compat");
        assert_eq!(spec.env[variable], "/prefix");
    }
}

#[test]
fn paths_stay_in_the_install_and_must_exist() {
    let dir = installed();
    let request = LaunchRequest::default();
    for path in ["../game.exe", "bin/missing.exe", ""] {
        let action = LaunchAction::primary("Play", path);
        assert!(
            matches!(
                action_command(&action, &request, dir.path()),
                Err(LaunchError::InvalidPath { .. })
            ),
            "{path}"
        );
    }
}
