use super::*;
use crate::{Hlc, OpChange, OpKind};
use serde_json::json;

fn op(n: u64) -> Value {
    let op = SyncOp::local(
        "dev",
        Hlc::new(1000 + n, 0),
        OpKind::Device,
        "dev",
        "",
        OpChange::Set(json!({"name": "a", "os": "linux"})),
    );
    serde_json::to_value(op).unwrap()
}

fn batch(ops: Vec<Value>) -> ChangeBatch {
    ChangeBatch {
        batch_id: Uuid::new_v4(),
        schema: OP_SCHEMA,
        ops,
        next: VersionVector::new(),
        more: false,
    }
}

#[test]
fn a_well_formed_batch_passes_and_serialises_camel_case() {
    let b = batch(vec![op(1), op(2)]);
    assert_eq!(b.check(), Ok(()));
    let json = serde_json::to_value(&b).unwrap();
    assert!(json.get("batchId").is_some());
    assert_eq!(json["batchId"], b.batch_id.hyphenated().to_string());
}

#[test]
fn limits_and_schema_are_enforced() {
    let many = batch((0..2001).map(op).collect());
    assert!(matches!(many.check(), Err(BatchError::TooManyOps { .. })));
    assert_eq!(batch((0..2000).map(op).collect()).check(), Ok(()));

    let mut wrong = batch(vec![op(1)]);
    wrong.schema = 2;
    assert!(matches!(
        wrong.check(),
        Err(BatchError::Schema { found: 2 })
    ));

    let mut big = op(1);
    big["pad"] = json!("x".repeat(200_000));
    let large = batch(vec![big; 22]);
    assert!(matches!(large.check(), Err(BatchError::TooLarge { .. })));
}

#[test]
fn a_malformed_op_names_its_index() {
    let b = batch(vec![op(1), json!({"nope": 1})]);
    assert!(matches!(b.check(), Err(BatchError::Op { index: 1, .. })));
    let mut bad = op(2);
    bad["opId"] = json!("wrong");
    assert!(matches!(
        batch(vec![bad]).check(),
        Err(BatchError::Op { index: 0, .. })
    ));
}
