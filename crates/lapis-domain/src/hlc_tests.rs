use super::*;

fn h(wall: u64, counter: u32) -> Hlc {
    Hlc::new(wall, counter)
}

#[test]
fn formats_and_parses_the_spec_example() {
    let clock = h(1_797_328_800_000, 3);
    assert_eq!(clock.to_string(), "0001797328800000-000003");
    assert_eq!("0001797328800000-000003".parse::<Hlc>().unwrap(), clock);
    assert_eq!(
        serde_json::to_string(&clock).unwrap(),
        "\"0001797328800000-000003\""
    );
    let back: Hlc = serde_json::from_str("\"0001797328800000-000003\"").unwrap();
    assert_eq!(back, clock);
}

#[test]
fn parse_is_strict() {
    for bad in [
        "",
        "1-1",
        "0001797328800000-00003",
        "0001797328800000-0000003",
        "0001797328800000_000003",
        "000179732880000a-000003",
        "0001797328800000-00000x",
        "+001797328800000-000003",
        " 001797328800000-000003",
    ] {
        assert!(
            matches!(bad.parse::<Hlc>(), Err(HlcError::Parse(_))),
            "{bad}"
        );
    }
}

#[test]
fn string_order_is_clock_order() {
    let clocks = [
        h(0, 0),
        h(0, 9),
        h(0, 10),
        h(5, 0),
        h(1_000, 999_999),
        h(1_001, 0),
    ];
    for pair in clocks.windows(2) {
        assert!(pair[0] < pair[1]);
        assert!(pair[0].to_string() < pair[1].to_string());
    }
}

#[test]
fn tick_moves_forward_and_survives_a_backwards_wall_clock() {
    assert_eq!(h(10, 4).tick(20).unwrap(), h(20, 0));
    assert_eq!(h(10, 4).tick(10).unwrap(), h(10, 5));
    assert_eq!(h(10, 4).tick(3).unwrap(), h(10, 5));
}

#[test]
fn counter_rollover_takes_the_next_millisecond_logically() {
    assert_eq!(h(10, HLC_MAX_COUNTER).tick(10).unwrap(), h(11, 0));
    assert_eq!(h(10, HLC_MAX_COUNTER).tick(2).unwrap(), h(11, 0));
    assert_eq!(h(11, 0).tick(10).unwrap(), h(11, 1));
}

#[test]
fn wall_overflow_is_an_error() {
    assert_eq!(
        h(HLC_MAX_WALL, HLC_MAX_COUNTER).tick(0),
        Err(HlcError::Overflow)
    );
    assert_eq!(h(0, 0).tick(HLC_MAX_WALL + 1), Err(HlcError::Overflow));
}

#[test]
fn receive_covers_the_four_counter_branches() {
    let local = h(100, 5);
    // l' == l == lm
    let r = local.receive(h(100, 9), 50).unwrap();
    assert_eq!((r.clock, r.skewed), (h(100, 10), false));
    let r = local.receive(h(100, 2), 50).unwrap();
    assert_eq!(r.clock, h(100, 6));
    // l' == l only
    assert_eq!(local.receive(h(90, 40), 50).unwrap().clock, h(100, 6));
    // l' == lm only
    assert_eq!(local.receive(h(120, 7), 50).unwrap().clock, h(120, 8));
    // l' == pt only
    assert_eq!(local.receive(h(90, 40), 130).unwrap().clock, h(130, 0));
}

#[test]
fn receive_ties_with_the_physical_time_use_the_remote_counter() {
    // pt == lm > l: l' == lm
    assert_eq!(h(10, 5).receive(h(100, 7), 100).unwrap().clock, h(100, 8));
    // pt == l == lm
    assert_eq!(h(100, 5).receive(h(100, 7), 100).unwrap().clock, h(100, 8));
}

#[test]
fn a_remote_far_ahead_is_capped_and_flagged() {
    let pt = 1_000_000;
    let r = h(5, 0).receive(h(pt + HLC_SKEW_LIMIT_MS, 4), pt).unwrap();
    assert!(!r.skewed);
    assert_eq!(r.clock, h(pt + HLC_SKEW_LIMIT_MS, 5));

    let r = h(5, 0)
        .receive(h(pt + HLC_SKEW_LIMIT_MS + 1, 4), pt)
        .unwrap();
    assert!(r.skewed);
    // Capped at pt + 5 min; the remote counter is ignored.
    assert_eq!(r.clock, h(pt + HLC_SKEW_LIMIT_MS, 0));
}

#[test]
fn a_skewed_remote_still_bumps_a_local_clock_already_at_the_cap() {
    let pt = 1_000_000;
    let local = h(pt + HLC_SKEW_LIMIT_MS, 3);
    let r = local
        .receive(h(pt + HLC_SKEW_LIMIT_MS * 10, 99), pt)
        .unwrap();
    assert!(r.skewed);
    assert_eq!(r.clock, h(pt + HLC_SKEW_LIMIT_MS, 4));
}

#[test]
fn receive_counter_rollover_and_overflow() {
    let r = h(100, HLC_MAX_COUNTER).receive(h(100, 1), 50).unwrap();
    assert_eq!(r.clock, h(101, 0));
    assert_eq!(
        h(HLC_MAX_WALL, 0).receive(h(HLC_MAX_WALL, HLC_MAX_COUNTER), HLC_MAX_WALL),
        Err(HlcError::Overflow)
    );
}
