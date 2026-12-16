use std::time::Duration;

use super::*;

#[test]
fn a_burst_then_a_steady_rate() {
    let start = Instant::now();
    let mut bucket = Bucket::new(start);
    assert!((0..BURST).all(|_| bucket.take(start)));
    assert!(!bucket.take(start));

    let later = start + Duration::from_secs(1);
    assert!((0..PER_SECOND).all(|_| bucket.take(later)));
    assert!(!bucket.take(later));

    // Waiting long saves up no more than a burst.
    let much_later = later + Duration::from_secs(3600);
    assert!((0..BURST).all(|_| bucket.take(much_later)));
    assert!(!bucket.take(much_later));
}

#[test]
fn a_bucket_with_its_own_rate_holds_that_burst_and_refills_at_that_rate() {
    let start = Instant::now();
    let mut bucket = Bucket::with_rate(start, 10, 10);
    assert!((0..10).all(|_| bucket.take(start)));
    assert!(!bucket.take(start));

    // Half a second gives back five.
    let later = start + Duration::from_millis(500);
    assert!((0..5).all(|_| bucket.take(later)));
    assert!(!bucket.take(later));

    // Waiting long saves up no more than its burst.
    let much_later = later + Duration::from_secs(3600);
    assert!((0..10).all(|_| bucket.take(much_later)));
    assert!(!bucket.take(much_later));
}
