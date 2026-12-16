use super::*;

fn game() -> Uuid {
    Uuid::parse_str("11111111-2222-3333-4444-555555555555").unwrap()
}

fn node(parents: &[&str], wall: u64, device: &str) -> NodeInfo {
    NodeInfo {
        parents: parents.iter().map(|p| (*p).to_owned()).collect(),
        order: (Hlc::new(wall, 0), device.to_owned()),
    }
}

fn graph(entries: &[(&str, NodeInfo)]) -> BTreeMap<String, NodeInfo> {
    entries
        .iter()
        .map(|(id, info)| ((*id).to_owned(), info.clone()))
        .collect()
}

fn heads(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(d, n)| ((*d).to_owned(), (*n).to_owned()))
        .collect()
}

#[test]
fn no_heads_is_nothing_to_decide() {
    assert_eq!(
        reduce_heads(&game(), &BTreeMap::new(), &BTreeMap::new()),
        HeadsOutcome::NoHeads
    );
}

#[test]
fn a_chain_is_one_history() {
    let nodes = graph(&[
        ("a", node(&[], 1, "x")),
        ("b", node(&["a"], 2, "x")),
        ("c", node(&["b"], 3, "y")),
    ]);
    let outcome = reduce_heads(&game(), &heads(&[("x", "b"), ("y", "c")]), &nodes);
    assert_eq!(outcome, HeadsOutcome::Single { node: "c".into() });
}

#[test]
fn equal_heads_are_one_history() {
    let nodes = graph(&[("a", node(&[], 1, "x"))]);
    let outcome = reduce_heads(&game(), &heads(&[("x", "a"), ("y", "a")]), &nodes);
    assert_eq!(outcome, HeadsOutcome::Single { node: "a".into() });
}

#[test]
fn divergent_heads_conflict_with_a_stable_id() {
    let nodes = graph(&[
        ("a", node(&[], 1, "x")),
        ("b", node(&["a"], 2, "x")),
        ("c", node(&["a"], 2, "y")),
    ]);
    let one = reduce_heads(&game(), &heads(&[("x", "b"), ("y", "c")]), &nodes);
    let other = reduce_heads(&game(), &heads(&[("y", "c"), ("x", "b")]), &nodes);
    assert_eq!(one, other);
    let HeadsOutcome::Conflict { id, heads } = one else {
        panic!("expected a conflict");
    };
    assert_eq!(heads, vec!["b".to_owned(), "c".to_owned()]);
    assert_eq!(id, conflict_id(&game(), &["c".to_owned(), "b".to_owned()]));
    // The documented bytes: "<game>\nb\nc".
    let hex = blake3::hash(b"11111111-2222-3333-4444-555555555555\nb\nc").to_hex();
    assert_eq!(id, format!("sc_{}", &hex.as_str()[..32]));
    assert_eq!(id, "sc_27b794f89959f3095e75ebc4ea19768a");
}

#[test]
fn a_missing_ancestor_waits() {
    let nodes = graph(&[("b", node(&["a"], 2, "x"))]);
    let outcome = reduce_heads(&game(), &heads(&[("x", "b")]), &nodes);
    assert_eq!(
        outcome,
        HeadsOutcome::Waiting {
            missing: ["a".to_owned()].into()
        }
    );
    let outcome = reduce_heads(&game(), &heads(&[("x", "b"), ("y", "z")]), &nodes);
    assert!(matches!(outcome, HeadsOutcome::Waiting { missing } if missing.len() == 2));
}

#[test]
fn a_merge_node_clears_the_divergence() {
    let nodes = graph(&[
        ("a", node(&[], 1, "x")),
        ("b", node(&["a"], 2, "x")),
        ("c", node(&["a"], 2, "y")),
        ("m", node(&["b", "c"], 3, "x")),
    ]);
    let outcome = reduce_heads(&game(), &heads(&[("x", "m"), ("y", "c")]), &nodes);
    assert_eq!(outcome, HeadsOutcome::Single { node: "m".into() });
}

#[test]
fn sibling_merge_nodes_collapse_to_the_newest() {
    let nodes = graph(&[
        ("a", node(&[], 1, "x")),
        ("b", node(&["a"], 2, "x")),
        ("c", node(&["a"], 2, "y")),
        ("m1", node(&["b", "c"], 3, "x")),
        ("m2", node(&["c", "b"], 4, "y")),
    ]);
    let outcome = reduce_heads(&game(), &heads(&[("x", "m1"), ("y", "m2")]), &nodes);
    assert_eq!(outcome, HeadsOutcome::Single { node: "m2".into() });
}
