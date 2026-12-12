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
