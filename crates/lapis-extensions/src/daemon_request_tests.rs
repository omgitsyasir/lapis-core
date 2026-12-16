use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::*;

fn request(id: Value, writer: &mpsc::Sender<Vec<u8>>) -> SidecarRequest {
    SidecarRequest::new(id, "getGame".into(), json!({"gameId": "g"}), writer.clone())
}

fn read(lines: &mut mpsc::Receiver<Vec<u8>>) -> Value {
    let line = lines.try_recv().unwrap();
    assert_eq!(line.last(), Some(&b'\n'));
    serde_json::from_slice(&line).unwrap()
}

#[test]
fn answer_echoes_the_requests_own_id_string_or_number() {
    let (writer, mut lines) = mpsc::channel(8);
    request(json!("abc"), &writer).answer(json!({"x": 1}));
    request(json!(7), &writer).answer(Value::Null);

    assert_eq!(
        read(&mut lines),
        json!({"jsonrpc": "2.0", "id": "abc", "result": {"x": 1}})
    );
    assert_eq!(
        read(&mut lines),
        json!({"jsonrpc": "2.0", "id": 7, "result": null})
    );
    assert!(
        lines.try_recv().is_err(),
        "an answered request answers once"
    );
}

#[test]
fn fail_writes_32000_with_the_code_and_extra_data() {
    let (writer, mut lines) = mpsc::channel(8);
    request(json!(1), &writer).fail(
        "game.notFound",
        "no such game",
        Some(json!({"gameId": "g", "code": "ignored"})),
    );
    request(json!(2), &writer).fail("extension.rateLimited", "slow down", None);

    assert_eq!(
        read(&mut lines),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32000, "message": "no such game",
            "data": {"code": "game.notFound", "gameId": "g"}}})
    );
    assert_eq!(
        read(&mut lines)["error"]["data"],
        json!({"code": "extension.rateLimited"})
    );
}

#[test]
fn invalid_params_writes_32602() {
    let (writer, mut lines) = mpsc::channel(8);
    request(json!(3), &writer).invalid_params("gameId is missing");
    assert_eq!(
        read(&mut lines),
        json!({"jsonrpc": "2.0", "id": 3, "error": {"code": -32602, "message": "gameId is missing"}})
    );
}

#[test]
fn dropping_without_an_answer_writes_method_not_found() {
    let (writer, mut lines) = mpsc::channel(8);
    drop(request(json!("d"), &writer));
    request(json!("e"), &writer).not_found();

    let expected = |id: &str| json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "method not found"}});
    assert_eq!(read(&mut lines), expected("d"));
    assert_eq!(read(&mut lines), expected("e"));
    assert!(lines.try_recv().is_err());
}

#[test]
fn a_request_keeps_its_params_and_debug_hides_them() {
    let (writer, _lines) = mpsc::channel(8);
    let asked = request(json!(1), &writer);
    assert_eq!(asked.method, "getGame");
    assert_eq!(asked.params, json!({"gameId": "g"}));
    assert!(!format!("{asked:?}").contains("gameId"));
}

#[test]
fn the_65th_queued_request_is_answered_rate_limited() {
    let (writer, mut lines) = mpsc::channel(8);
    let (queue, mut asked) = mpsc::channel(REQUESTS_QUEUE);
    for n in 0..=REQUESTS_QUEUE {
        offer(&queue, request(json!(n), &writer));
    }

    let failure = read(&mut lines);
    assert_eq!(failure["id"], REQUESTS_QUEUE);
    assert_eq!(failure["error"]["data"]["code"], "extension.rateLimited");
    assert!(
        lines.try_recv().is_err(),
        "the 64 queued ones wait unanswered"
    );
    let mut queued = 0;
    while let Ok(request) = asked.try_recv() {
        request.answer(Value::Null);
        queued += 1;
    }
    assert_eq!(queued, REQUESTS_QUEUE);
}

#[test]
fn a_queue_nobody_reads_answers_method_not_found() {
    let (writer, mut lines) = mpsc::channel(8);
    let (queue, asked) = mpsc::channel(REQUESTS_QUEUE);
    drop(asked);
    offer(&queue, request(json!(1), &writer));
    assert_eq!(read(&mut lines)["error"]["code"], -32601);
}
