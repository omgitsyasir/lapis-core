use lapis_domain::HeadsOutcome;

use super::NodeTarget;
use crate::test_nodes::{Device, at, game};

fn pair(dir: &std::path::Path) -> (Device, Device) {
    let entity = game();
    (
        Device::new(dir, "a", &entity),
        Device::new(dir, "b", &entity),
    )
}

#[test]
fn adopting_a_remote_node_restores_its_files_and_moves_the_head_without_a_new_node() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = pair(dir.path());
    a.put("one");
    a.session().pre_launch(at(1)).unwrap();
    // `b` builds on what `a` has: it takes a's history first.
    b.take_history(&a);
    b.put("two");
    let tip = {
        let mut first = b.session();
        first.pre_launch(at(2)).unwrap();
        let _ = &mut first;
        b.store
            .save_nodes(b.game)
            .unwrap()
            .into_iter()
            .find(|n| n.device_id == "b")
            .unwrap()
    };
    a.take_history(&b);
    let before = a.store.save_nodes(a.game).unwrap().len();
    let session = a.session();
    assert!(session.live_matches_head().unwrap());
    let save_id = session.snapshots.import_manifest(&tip.manifest).unwrap();

    let target = NodeTarget::Adopt {
        node: tip.node.clone(),
        manifest: tip.manifest.clone(),
    };
    session.restore_node(&save_id, target, at(10)).unwrap();

    assert_eq!(a.read(), "two");
    assert_eq!(a.store.save_nodes(a.game).unwrap().len(), before);
    assert_eq!(
        a.store.save_merge_state(a.game).unwrap(),
        HeadsOutcome::Single { node: tip.node }
    );
    assert!(session.live_matches_head().unwrap());
}

#[test]
fn a_merge_node_joins_the_heads_and_ends_the_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = pair(dir.path());
    a.put("mine");
    a.session().pre_launch(at(1)).unwrap();
    b.put("theirs");
    b.session().pre_launch(at(2)).unwrap();
    a.take_history(&b);
    assert_eq!(a.store.save_conflicts(Some(a.game)).unwrap().len(), 1);
    let nodes = a.store.save_nodes(a.game).unwrap();
    let theirs = nodes.iter().find(|n| n.device_id == "b").unwrap().clone();
    let mine = nodes.iter().find(|n| n.device_id == "a").unwrap().clone();
    let session = a.session();
    let save_id = session.snapshots.import_manifest(&theirs.manifest).unwrap();

    let target = NodeTarget::Merge {
        parents: vec![mine.node.clone(), theirs.node.clone()],
        manifest: theirs.manifest.clone(),
        labels: vec![],
    };
    session.restore_node(&save_id, target, at(10)).unwrap();

    assert_eq!(a.read(), "theirs");
    assert!(a.store.save_conflicts(Some(a.game)).unwrap().is_empty());
    let merged = a
        .store
        .save_nodes(a.game)
        .unwrap()
        .into_iter()
        .find(|n| n.parents.len() == 2)
        .unwrap();
    assert!(merged.head_of.contains(&"a".to_owned()));
}

#[test]
fn keeping_local_records_a_merge_without_touching_files() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = pair(dir.path());
    a.put("mine");
    a.session().pre_launch(at(1)).unwrap();
    b.put("theirs");
    b.session().pre_launch(at(2)).unwrap();
    a.take_history(&b);
    let nodes = a.store.save_nodes(a.game).unwrap();
    let theirs = nodes
        .iter()
        .find(|n| n.device_id == "b")
        .unwrap()
        .node
        .clone();
    let mine = nodes.iter().find(|n| n.device_id == "a").unwrap().clone();

    let target = NodeTarget::Merge {
        parents: vec![mine.node.clone(), theirs],
        manifest: mine.manifest.clone(),
        labels: vec![],
    };
    a.session().record_merge(target, at(5), at(11)).unwrap();

    assert_eq!(a.read(), "mine");
    assert!(a.store.save_conflicts(Some(a.game)).unwrap().is_empty());
}

#[test]
fn a_changed_file_means_the_live_saves_no_longer_match_the_head() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _) = pair(dir.path());
    let session = a.session();
    assert!(session.live_matches_head().unwrap());
    a.put("one");
    assert!(!session.live_matches_head().unwrap());
    session.pre_launch(at(1)).unwrap();
    assert!(session.live_matches_head().unwrap());
    a.put("two");
    assert!(!session.live_matches_head().unwrap());
}
