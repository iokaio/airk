// SPDX-License-Identifier: Apache-2.0
use super::*;

#[test]
fn expiry_markers_keep_the_latest_deadlines_when_observed_out_of_order() {
    let mut claims = Claims::default();
    let start = Instant::now();
    let conversation = Incarnation::from_bytes([1; 16]);
    let key = |n: usize| {
        (
            conversation,
            Incarnation::from_bytes((n as u128).to_be_bytes()),
        )
    };
    let deadline = |n: usize| start + Duration::from_millis(n as u64);

    for n in 1..=MAX_CLICKS {
        remember_expiry(&mut claims.expired, deadline(n), key(MAX_CLICKS - n));
    }
    // A sweep can discover an older deadline after newer clicks have expired.
    let late_observation = key(MAX_CLICKS);
    remember_expiry(&mut claims.expired, start, late_observation);
    assert_eq!(claims.expired.len(), MAX_CLICKS);
    assert!(!claims.take_expired(late_observation));

    let newest = key(MAX_CLICKS + 1);
    remember_expiry(&mut claims.expired, deadline(MAX_CLICKS + 1), newest);
    assert_eq!(claims.expired.len(), MAX_CLICKS);
    assert!(!claims.take_expired(key(MAX_CLICKS - 1)));
    assert!(claims.take_expired(newest));
    for n in 2..=MAX_CLICKS {
        assert!(claims.take_expired(key(MAX_CLICKS - n)));
    }
    assert!(claims.expired.is_empty());
}
