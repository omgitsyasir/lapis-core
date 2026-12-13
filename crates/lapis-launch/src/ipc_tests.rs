use std::time::Duration;

use lapis_domain::{Os, PrefixTarget, Runtime};

use super::*;
use crate::companion::tests::{Plays, open, source};
use crate::test_support::{Behavior, Fixture, wait_until};
use crate::{Compat, ProcessSpec};

const ENDPOINT: &str = "the-endpoint";

fn fixture() -> Fixture {
    let mut f = Fixture::new();
    f.ipc_endpoint = Some(ENDPOINT.to_owned());
    f
}

fn told(spec: &ProcessSpec) -> Option<(&str, &str)> {
    let endpoint = spec.env.get(ENDPOINT_VARIABLE)?;
    Some((endpoint, spec.env.get(TOKEN_VARIABLE)?))
}

fn token_of(f: &Fixture, run: usize) -> String {
    let specs = f.runner.specs();
    let games = specs.iter().filter(|s| s.program.ends_with("game.exe"));
    let spec = games.clone().nth(run).unwrap();
    told(spec).unwrap().1.to_owned()
}

#[tokio::test]
async fn a_native_run_is_told_the_endpoint_and_a_token_of_its_own() {
    let f = fixture();
    f.edit(|g| {
        let env = &mut g.actions[0].env;
        env.insert("lapis_ipc_token".to_owned(), "mine".to_owned());
        g.scripts.pre_launch = f.hook("pre");
    });
    let launcher = f.launcher().await;

    let handle = launcher.launch(f.request()).await.unwrap();
    let token = token_of(&f, 0);
    let specs = f.runner.specs();
    assert_eq!(told(&specs[0]), None, "a hook is told nothing");
    assert_eq!(told(&specs[1]), Some((ENDPOINT, token.as_str())));
    assert!(!specs[1].env.contains_key("lapis_ipc_token"));
    assert!(token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()));

    assert_eq!(launcher.ipc_run(&token).await.unwrap(), Some(f.game));
    assert_eq!(launcher.ipc_run(&token[1..]).await.unwrap(), None);
    assert_eq!(launcher.ipc_run("").await.unwrap(), None);
    let held = launcher.ipc_token(f.game).await.unwrap().unwrap();
    assert_eq!(held.expose(), token);
    assert_eq!(format!("{held:?}"), "IpcToken(..)");
    let record: RunRecord = f.store.setting(&run_record_key(f.game)).unwrap().unwrap();
    assert!(!format!("{record:?}").contains(&token));

    f.runner.exit(0);
    handle.wait().await;
    assert_eq!(launcher.ipc_run(&token).await.unwrap(), None);
    assert!(launcher.ipc_token(f.game).await.unwrap().is_none());

    let again = launcher.launch(f.request()).await.unwrap();
    assert_ne!(token_of(&f, 1), token);
    again.wait().await;
}

#[tokio::test]
async fn a_launch_that_fails_leaves_no_token() {
    let f = fixture();
    f.runner.set("game.exe", Behavior::SpawnError);
    let launcher = f.launcher().await;

    launcher.launch(f.request()).await.unwrap_err();

    let token = token_of(&f, 0);
    assert_eq!(launcher.ipc_run(&token).await.unwrap(), None);
}

#[tokio::test]
async fn wine_runs_and_an_engine_without_ipc_are_told_nothing() {
    let f = fixture();
    f.edit(|g| g.actions[0].runtime = Runtime::Wine);
    let (launcher, _) = f.open_on(Os::Linux).await;
    let mut request = f.request();
    request.compat = Some(Compat {
        program: "game.exe".to_owned(),
        args: Vec::new(),
        env: Default::default(),
        prefix: PrefixTarget::new(f.path("prefix"), "me"),
    });
    let handle = launcher.launch(request).await.unwrap();
    assert_eq!(told(&f.runner.specs()[0]), None);
    assert!(launcher.ipc_token(f.game).await.unwrap().is_none());
    f.runner.exit(0);
    handle.wait().await;

    let plain = Fixture::new();
    let launcher = plain.launcher().await;
    let handle = launcher.launch(plain.request()).await.unwrap();
    assert_eq!(told(&plain.runner.specs()[0]), None);
    plain.runner.exit(0);
    handle.wait().await;
}

#[tokio::test]
async fn a_later_launcher_knows_the_run_until_it_is_forgotten() {
    let f = fixture();
    let first = f.launcher().await;
    drop(first.launch(f.request()).await.unwrap());
    let token = token_of(&f, 0);
    first.shutdown().await;

    let launcher = f.launcher().await;
    assert_eq!(launcher.ipc_run(&token).await.unwrap(), Some(f.game));
    let held = launcher.ipc_token(f.game).await.unwrap().unwrap();
    assert_eq!(held.expose(), token);

    launcher.forget_run(f.game).await.unwrap();
    wait_until(|| f.state() == lapis_domain::GameState::Installed).await;
    assert_eq!(launcher.ipc_run(&token).await.unwrap(), None);
    assert!(launcher.ipc_token(f.game).await.unwrap().is_none());
}

#[test]
fn a_record_from_before_tokens_still_loads() {
    let json = r#"{"sessionId":"00000000-0000-0000-0000-000000000000",
        "runtime":"native","prefix":null,"fingerprint":null}"#;
    let record: std::result::Result<RunRecord, _> = serde_json::from_str(json);
    assert!(record.unwrap().ipc_token.is_none());
}

#[tokio::test]
async fn a_wine_run_gets_a_token_only_for_a_companion_to_use() {
    for installed in [true, false] {
        let f = Fixture::new();
        f.edit(|g| g.actions[0].runtime = Runtime::Wine);
        let mut source = source(&f);
        source.installed = installed;
        let bed = open(f, Plays::Stays, source, Os::Linux, Duration::ZERO).await;
        let mut request = bed.f.request();
        request.compat = Some(Compat {
            program: "game.exe".to_owned(),
            args: Vec::new(),
            env: Default::default(),
            prefix: PrefixTarget::new(bed.f.path("prefix"), "me"),
        });
        let handle = bed.launcher.launch(request).await.unwrap();

        assert_eq!(told(&bed.f.runner.specs()[0]), None);
        if installed {
            bed.started().await;
            let token = bed.companions()[0].env[TOKEN_VARIABLE].clone();
            let run = bed.launcher.ipc_run(&token).await.unwrap();
            assert_eq!(run, Some(bed.f.game));
        } else {
            let token = bed.launcher.ipc_token(bed.f.game).await.unwrap();
            assert!(token.is_none());
        }

        bed.f.runner.exit(0);
        handle.wait().await;
        bed.launcher.shutdown().await;
        assert_eq!(bed.companions().len(), usize::from(installed));
    }
}
