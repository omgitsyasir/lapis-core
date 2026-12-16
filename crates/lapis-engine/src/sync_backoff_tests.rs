use std::time::Duration;

use tokio::time::Instant;

use super::*;

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[test]
fn retries_come_after_30_s_doubling_to_30_min() {
    let wanted = [30, 60, 120, 240, 480, 960, 1800, 1800, 1800];
    for (i, want) in wanted.iter().enumerate() {
        assert_eq!(retry_delay(u32::try_from(i).unwrap() + 1), secs(*want));
    }
    assert_eq!(retry_delay(u32::MAX), RETRY_LAST);
}

#[tokio::test(start_paused = true)]
async fn a_retryable_failure_waits_and_a_success_forgets() {
    let backoff = Backoff::default();
    let start = Instant::now();
    backoff.report("r", Ended::Retryable, start);
    assert!(backoff.blocks("r", start + secs(29)));
    assert!(!backoff.blocks("r", start + secs(30)));
    backoff.report("r", Ended::Retryable, start + secs(30));
    assert!(backoff.blocks("r", start + secs(89)));
    assert!(!backoff.blocks("r", start + secs(90)));
    backoff.report("r", Ended::Ok, start + secs(90));
    assert_eq!(backoff.wait_of("r"), Wait::None);
    assert!(!backoff.blocks("other", start));
}

#[tokio::test(start_paused = true)]
async fn a_failure_that_needs_the_user_blocks_until_cleared() {
    let backoff = Backoff::default();
    let start = Instant::now();
    backoff.report("r", Ended::NeedsUser, start);
    assert!(backoff.blocks("r", start + secs(86_400)));
    // Another failure does not turn it back into a retry.
    backoff.report("r", Ended::Retryable, start);
    assert!(!matches!(backoff.wait_of("r"), Wait::User));
    backoff.report("r", Ended::NeedsUser, start);
    backoff.clear("r");
    assert!(!backoff.blocks("r", start));
}

#[tokio::test(start_paused = true)]
async fn reconnecting_makes_retries_due_but_not_user_waits() {
    let backoff = Backoff::default();
    let now = Instant::now();
    backoff.report("a", Ended::Retryable, now);
    backoff.report("b", Ended::NeedsUser, now);
    assert_eq!(backoff.reconnected(now), vec!["a".to_owned()]);
    assert!(!backoff.blocks("a", now));
    assert!(backoff.blocks("b", now));
}

#[test]
fn codes_decide_what_a_failure_needs() {
    assert_eq!(Ended::of_failure("remote.offline", false), Ended::Retryable);
    assert_eq!(
        Ended::of_failure("extension.notRunning", false),
        Ended::Retryable
    );
    assert_eq!(Ended::of_failure("remote.failed", true), Ended::Retryable);
    assert_eq!(Ended::of_failure("remote.failed", false), Ended::NeedsUser);
    assert_eq!(
        Ended::of_failure("remote.quota-exceeded", false),
        Ended::NeedsUser
    );
}
