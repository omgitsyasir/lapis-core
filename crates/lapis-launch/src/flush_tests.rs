use lapis_domain::{OverlayBinding, OverlayTextFile, SavePathRule, overlay_bindings_key};

use super::*;
use crate::LaunchHandle;
use crate::test_support::Fixture;

async fn running(f: &Fixture) -> (GameLauncher, LaunchHandle) {
    let launcher = f.launcher().await;
    let handle = launcher.launch(f.request()).await.unwrap();
    (launcher, handle)
}

fn saved(outcome: FlushOutcome) -> String {
    match outcome {
        FlushOutcome::Saved(id) => id,
        other => panic!("{other:?}"),
    }
}

/// Oldest first: each entry's id and parent.
fn lineage(f: &Fixture) -> Vec<(String, Option<String>)> {
    let mut history = f.store.save_history(f.game, 20).unwrap();
    history.reverse();
    let entry = |e: lapis_domain::SaveLineageEntry| (e.save_id, e.parent_save_id);
    history.into_iter().map(entry).collect()
}

#[tokio::test]
async fn a_flush_records_the_saves_once_and_the_exit_compares_with_it() {
    let f = Fixture::new();
    let (launcher, handle) = running(&f).await;
    let flush = || launcher.flush_saves(f.game);
    assert_eq!(flush().await.unwrap(), FlushOutcome::Unchanged);
    let before = lineage(&f)[0].0.clone();

    f.put("game/save/slot", "during");
    let during = saved(flush().await.unwrap());
    assert_eq!(flush().await.unwrap(), FlushOutcome::Unchanged);

    f.runner.exit(0);
    assert_eq!(handle.wait().await.save_id, None, "nothing since the flush");
    assert_eq!(lineage(&f).len(), 2);
    assert_eq!(lineage(&f)[1], (during, Some(before)));

    let off = flush().await.unwrap();
    assert_eq!(off, FlushOutcome::Skipped(FlushSkip::NotRunning));
}

#[tokio::test]
async fn going_back_to_the_pre_launch_state_after_a_flush_is_still_recorded() {
    let f = Fixture::new();
    let (launcher, handle) = running(&f).await;
    let before = lineage(&f)[0].0.clone();
    f.put("game/save/slot", "during");
    let during = saved(launcher.flush_saves(f.game).await.unwrap());

    f.put("game/save/slot", "before");
    f.runner.exit(0);

    assert_eq!(handle.wait().await.save_id.as_ref(), Some(&before));
    assert_eq!(lineage(&f).len(), 3);
    assert_eq!(lineage(&f)[2], (before, Some(during)));
}

#[tokio::test]
async fn nothing_is_recorded_while_a_save_holds_what_lapis_put_there() {
    let skipped = |rule: &'static str, overlay: bool| async move {
        let f = Fixture::new();
        f.edit(|g| g.save_paths.push(SavePathRule::file(rule, vec![])));
        if overlay {
            let binding = OverlayBinding {
                extension_id: "pack".to_owned(),
                confirmed: false,
                extra_files: vec![OverlayTextFile {
                    path: "mods/pack.cfg".to_owned(),
                    text: "on".to_owned(),
                }],
            };
            f.store
                .set_setting(&overlay_bindings_key(f.game), &vec![binding])
                .unwrap();
        }
        let (launcher, handle) = running(&f).await;
        let entries = lineage(&f).len();
        f.put("game/save/slot", "during");
        let outcome = launcher.flush_saves(f.game).await.unwrap();
        assert_eq!(lineage(&f).len(), entries);
        f.runner.exit(0);
        handle.wait().await;
        outcome
    };
    assert_eq!(
        skipped("{InstallDir}/video.ini", false).await,
        FlushOutcome::Skipped(FlushSkip::ConfigSwapped)
    );
    assert_eq!(
        skipped("{InstallDir}/mods", true).await,
        FlushOutcome::Skipped(FlushSkip::Overlaid)
    );
}
