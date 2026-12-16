use lapis_domain::Runtime;

use crate::test_support::Fixture;

#[tokio::test]
async fn a_running_game_has_the_context_of_its_run() {
    let f = Fixture::new();
    let launcher = f.launcher().await;
    assert!(launcher.run_context(f.game).await.unwrap().is_none());

    let handle = launcher.launch(f.request()).await.unwrap();
    let context = launcher.run_context(f.game).await.unwrap().unwrap();

    assert_eq!(context.runtime, Runtime::Native);
    assert_eq!(Some(context.install_dir), f.entity().install_dir);

    f.runner.exit(0);
    handle.wait().await;
    assert!(launcher.run_context(f.game).await.unwrap().is_none());
}
