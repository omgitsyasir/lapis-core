use super::*;

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// Each exit follows `after` seconds of life, then `gap` seconds of waiting.
fn crash(restarts: &mut Restarts, now: &mut Instant, up: u64) -> Next {
    let started = *now;
    *now += secs(up);
    restarts.on_exit(started, *now)
}

#[tokio::test(start_paused = true)]
async fn delays_double_up_to_five_minutes() {
    let mut restarts = Restarts::default();
    let mut now = Instant::now();
    let mut delays = Vec::new();
    for _ in 0..4 {
        let Next::Restart(delay) = crash(&mut restarts, &mut now, 1) else {
            panic!()
        };
        delays.push(delay.as_secs());
        now += delay;
        // Keep the window empty so only the delays are looked at.
        restarts.exits.clear();
    }
    assert_eq!(delays, [1, 2, 4, 8]);
    for _ in 0..12 {
        restarts.exits.clear();
        let Next::Restart(delay) = crash(&mut restarts, &mut now, 1) else {
            panic!()
        };
        assert!(delay <= secs(300));
    }
    restarts.exits.clear();
    assert_eq!(crash(&mut restarts, &mut now, 1), Next::Restart(secs(300)));
}

#[tokio::test(start_paused = true)]
async fn ten_minutes_up_starts_the_delays_over() {
    let mut restarts = Restarts::default();
    let mut now = Instant::now();
    assert_eq!(crash(&mut restarts, &mut now, 1), Next::Restart(secs(1)));
    assert_eq!(crash(&mut restarts, &mut now, 1), Next::Restart(secs(2)));

    assert_eq!(crash(&mut restarts, &mut now, 600), Next::Restart(secs(1)));
    assert_eq!(crash(&mut restarts, &mut now, 599), Next::Restart(secs(2)));
}

#[tokio::test(start_paused = true)]
async fn five_exits_within_ten_minutes_give_up_until_reset() {
    let mut restarts = Restarts::default();
    let mut now = Instant::now();
    for _ in 0..4 {
        assert!(matches!(
            crash(&mut restarts, &mut now, 1),
            Next::Restart(_)
        ));
    }
    assert_eq!(crash(&mut restarts, &mut now, 1), Next::GiveUp);

    restarts.reset();
    assert_eq!(crash(&mut restarts, &mut now, 1), Next::Restart(secs(1)));
}

#[tokio::test(start_paused = true)]
async fn exits_spread_over_more_than_ten_minutes_are_no_loop() {
    let mut restarts = Restarts::default();
    let mut now = Instant::now();
    for _ in 0..10 {
        assert!(matches!(
            crash(&mut restarts, &mut now, 200),
            Next::Restart(_)
        ));
    }
}

#[tokio::test(start_paused = true)]
async fn requested_starts_are_counted_but_are_no_exits() {
    let mut restarts = Restarts::default();
    for _ in 0..10 {
        restarts.on_requested();
    }
    assert_eq!(restarts.total(), 10);
    let mut now = Instant::now();
    assert_eq!(crash(&mut restarts, &mut now, 1), Next::Restart(secs(1)));
    assert_eq!(restarts.total(), 11);
}

#[test]
fn states_serialize_in_camel_case() {
    assert_eq!(
        serde_json::to_string(&DaemonState::Backoff).unwrap(),
        "\"backoff\""
    );
    assert_eq!(
        serde_json::to_string(&DaemonState::Starting).unwrap(),
        "\"starting\""
    );
}
