use lapis_domain::{Hlc, JOIN_TTL_MS, JoinRequestRecord, base64url_encode, join_code};
use lapis_store::IdentityOpRow;
use serde_json::{Value, json};

use super::join_check::{
    JoinMemory, is_expired, is_full, open_requests, parse_request, real_code, shares_code, visible,
};

const HOUR: i64 = 60 * 60 * 1000;

fn id(n: u32) -> String {
    format!("00000000-0000-4000-8000-{n:012x}")
}

fn record(n: u32, device: &str, created: i64) -> JoinRequestRecord {
    JoinRequestRecord {
        request_id: id(n),
        device_id: device.to_owned(),
        join_key: base64url_encode(&[n as u8; 32]),
        name: "Laptop".into(),
        os: "linux".into(),
        created_at_ms: created,
        expires_at_ms: created + JOIN_TTL_MS,
    }
}

fn row(entity: &str, value: Option<Value>) -> IdentityOpRow {
    IdentityOpRow {
        entity: entity.to_owned(),
        hlc: Hlc::default(),
        device_id: "d".into(),
        value,
    }
}

fn row_of(record: &JoinRequestRecord) -> IdentityOpRow {
    row(&record.request_id, serde_json::to_value(record).ok())
}

#[test]
fn a_mismatch_is_counted_and_the_second_cancels() {
    let mut memory = JoinMemory::default();
    assert!(!memory.mismatch("r", 0));
    assert!(memory.mismatch("r", 1));
    assert!(!memory.mismatch("other", 1));
    memory.end("r", 2);
    // Ending forgets the count: a new request id starts at none.
    assert!(!memory.mismatch("r", 3));
}

#[test]
fn an_ended_request_is_remembered_for_a_day_and_then_forgotten() {
    let mut memory = JoinMemory::default();
    assert!(!memory.is_ended("r", 0));
    memory.end("r", 10);
    assert!(memory.is_ended("r", 10 + 24 * HOUR - 1));
    assert!(!memory.is_ended("r", 10 + 24 * HOUR));
    memory.mismatch("m", 0);
    assert!(!memory.is_ended("m", 0));
    // A count older than a day is dropped as well.
    assert!(!memory.mismatch("m", 24 * HOUR + 5));
}

#[test]
fn only_well_formed_unexpired_ungranted_requests_are_open_oldest_first() {
    let (a, b, c) = (
        record(1, "x", 300),
        record(2, "x", 100),
        record(3, "y", 200),
    );
    let mut bad = record(4, "y", 50);
    bad.name = "  ".into();
    let granted = record(5, "y", 60);
    let expired = record(6, "y", 0);
    let requests = vec![
        row_of(&a),
        row_of(&b),
        row_of(&c),
        row_of(&bad),
        row_of(&granted),
        row_of(&expired),
        row(&id(7), None),
        row(&id(8), Some(json!({"requestId": id(8)}))),
        // A record under the wrong entity.
        row(&id(9), serde_json::to_value(&a).ok()),
    ];
    let grants = vec![row(&granted.request_id, Some(json!({})))];
    let now = JOIN_TTL_MS + 1;
    let open = open_requests(&requests, &grants, now);
    // `expired` ended at JOIN_TTL_MS; the rest started later.
    let ids: Vec<&str> = open.iter().map(|r| r.request_id.as_str()).collect();
    assert_eq!(ids, [id(2), id(3), id(1)]);
    assert!(is_expired(&expired, now));
    assert!(parse_request(&row(&id(7), None)).is_none());
}

#[test]
fn the_newest_three_of_a_device_and_ten_in_all_are_visible() {
    let mut open: Vec<JoinRequestRecord> = (0..5).map(|n| record(n, "x", i64::from(n))).collect();
    let kept = visible(&open);
    let ids: Vec<String> = kept.iter().map(|r| r.request_id.clone()).collect();
    assert_eq!(ids, [id(2), id(3), id(4)]);

    open.clear();
    for n in 0..14u32 {
        open.push(record(n, &format!("d{}", n % 7), i64::from(n)));
    }
    let kept = visible(&open);
    assert_eq!(kept.len(), 10);
    assert_eq!(kept[0].request_id, id(4));
    assert_eq!(kept[9].request_id, id(13));
}

#[test]
fn a_device_is_full_at_three_or_the_mailbox_at_ten() {
    let three: Vec<_> = (0..3).map(|n| record(n, "x", i64::from(n))).collect();
    assert!(is_full(&three, "x"));
    assert!(!is_full(&three, "y"));
    let ten: Vec<_> = (0..10)
        .map(|n| record(n, &format!("d{n}"), i64::from(n)))
        .collect();
    assert!(is_full(&ten, "new"));
    assert!(!is_full(&ten[..9], "new"));
}

#[test]
fn the_real_code_is_the_one_the_domain_derives() {
    let r = record(1, "x", 0);
    assert_eq!(real_code(&r), join_code(&r.request_id, &[1; 32]));
}

#[test]
fn two_requests_with_one_code_share_it_and_a_lone_one_does_not() {
    let open = vec![record(1, "x", 0), record(2, "y", 1), record(3, "z", 2)];
    let same = |r: &JoinRequestRecord| {
        if r.request_id == id(3) {
            "B".into()
        } else {
            "A".to_owned()
        }
    };
    assert!(shares_code(&open, &id(1), &same));
    assert!(shares_code(&open, &id(2), &same));
    assert!(!shares_code(&open, &id(3), &same));
    assert!(!shares_code(&open, "unknown", &same));
    assert!(!shares_code(&open, &id(1), &real_code));
}
