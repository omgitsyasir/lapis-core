use lapis_domain::OpKind;

use super::V29;
use crate::beta11_fixture::{Beta11, user_key_op};

#[test]
fn the_migration_names_every_kind_that_is_not_synced() {
    for kind in OpKind::ALL {
        let named = V29.contains(&format!("'{}'", kind.as_str()));
        assert_eq!(named, !kind.dataset().is_synced(), "{}", kind.as_str());
    }
}

#[test]
fn received_rows_of_those_kinds_go_and_local_ones_stay() {
    let [local, remote] = [1, 2].map(user_key_op);
    let db = Beta11::new();
    db.row(&local, false, None)
        .row(&remote, true, Some("vault"));
    let (_dir, store) = db.upgrade();
    let held: Vec<String> = store
        .ops_since(0, 100)
        .unwrap()
        .into_iter()
        .map(|logged| logged.op.op_id)
        .collect();
    assert_eq!(held, [local["opId"].as_str().unwrap()]);
}
