//! `getGame` while a game runs: the playtime is the stored total, the live run is not in it.

use std::time::Duration;

use chrono::{TimeZone, Utc};
use serde_json::{Value, json};

use crate::test_feed::{GAME, feed};
use crate::test_remote::{run_for, run_until};

async fn playtime(f: &crate::test_feed::Feed, id: &str) -> Value {
    f.rig.sidecar.ask(id, "getGame", json!({"gameId": GAME}));
    let answered = run_until(Duration::from_secs(5), || async {
        f.rig.sidecar.answer_of(id).is_some()
    })
    .await;
    assert!(answered, "{id}");
    f.rig.sidecar.answer_of(id).unwrap()["result"]["playtime"].clone()
}

#[tokio::test(start_paused = true)]
async fn the_total_excludes_the_live_run_whatever_the_heartbeat_has_written() {
    let f = feed("open", &[], true, |bed| {
        let store = bed.store();
        let mut game = store.game(GAME).unwrap().unwrap();
        let started = Utc.timestamp_opt(1_700_000_000, 0).unwrap();
        game.playtime.record_session("another-device", started, 600);
        store.upsert_game(&game).unwrap();
    })
    .await;
    let stored =
        json!({"totalSeconds": 600, "sessionCount": 1, "lastPlayedAtMs": 1_700_000_000_000_i64});
    assert_eq!(playtime(&f, "idle").await, stored);

    f.launch(GAME).await;
    let store = f.rig.engine.shared().store.clone();
    let open = store.sessions(GAME).unwrap();
    assert!(open.len() == 1 && open[0].ended_at.is_none());
    assert_eq!(playtime(&f, "at-start").await, stored);

    // Two more heartbeats (a minute apart) and a good while of play: still the stored total.
    run_for(Duration::from_secs(130)).await;
    let open = store.sessions(GAME).unwrap();
    assert!(open[0].ended_at.is_none());
    assert!(open[0].last_seen >= Some(open[0].started_at));
    assert_eq!(playtime(&f, "mid-run").await, stored);

    // Once it ends, the session is in the total.
    f.rig.bed.runner.exit(0);
    let ended = run_until(Duration::from_secs(20), || async {
        store.sessions(GAME).unwrap()[0].ended_at.is_some()
    })
    .await;
    assert!(ended);
    let after = playtime(&f, "after").await;
    assert_eq!(after["sessionCount"], 2);
    assert!(after["totalSeconds"].as_u64().unwrap() >= 600);
}
