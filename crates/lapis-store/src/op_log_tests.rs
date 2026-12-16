use super::*;
use crate::test_support::{all_ops, game};

#[test]
fn ops_are_read_back_in_seq_order_in_pages() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(store.newest_op_seq().unwrap(), 0);
    store.upsert_game(&game(70)).unwrap();

    let all = all_ops(&store);
    assert!(all.len() > 3);
    assert_eq!(store.newest_op_seq().unwrap(), all.last().unwrap().seq);

    let mut seen = Vec::new();
    let mut after = 0;
    loop {
        let page = store.ops_since(after, 2).unwrap();
        if page.is_empty() {
            break;
        }
        assert!(page.len() <= 2);
        after = page.last().unwrap().seq;
        seen.extend(page);
    }
    assert_eq!(seen, all);
    assert!(all.iter().all(|l| !l.from_remote && l.applied));
    assert!(all.windows(2).all(|p| p[0].seq < p[1].seq));
    assert!(store.ops_since(0, 0).unwrap().is_empty());
}

#[test]
fn a_local_op_over_the_limit_fails_the_whole_write() {
    let store = Store::open_in_memory().unwrap();
    let mut huge = game(70);
    huge.title = "x".repeat(300_000);

    let error = store.upsert_game(&huge).unwrap_err();
    assert!(matches!(
        error,
        StoreError::Op(lapis_domain::OpError::TooLarge { .. })
    ));
    assert!(store.games().unwrap().is_empty());
    assert_eq!(store.newest_op_seq().unwrap(), 0);
}

#[test]
fn a_failing_write_leaves_no_ops_and_keeps_the_clock() {
    let store = Store::open_in_memory().unwrap();
    let clock = store.clock().unwrap();
    let failed: Result<()> = store.write(|tx| {
        crate::games::upsert_game_in(tx, &game(70))?;
        Err(StoreError::not_found("game", "x"))
    });
    assert!(failed.is_err());
    assert_eq!(store.newest_op_seq().unwrap(), 0);
    assert_eq!(store.clock().unwrap(), clock);
}
