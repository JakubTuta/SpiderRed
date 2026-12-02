//! Whole-home internet use, worked out from the router's byte counters (UPnP, ADR-017).
//!
//! The router counts every byte that crossed the internet link since it started. Two readings
//! some seconds apart give the speed in between.

use std::time::Duration;

use jiff::Timestamp;

/// Readings further apart than this say nothing about the speed now.
pub const MAX_GAP: Duration = Duration::from_mins(5);

/// Counters are 32 bits wide on most routers and wrap around at this value.
const COUNTER_WRAP: u64 = 1 << 32;

/// One reading of the router's counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counters {
    /// Bytes received from the internet since the router counted from zero.
    pub received: u64,
    /// Bytes sent to the internet.
    pub sent: u64,
    /// When the reading was taken.
    pub at: Timestamp,
}

/// Bytes per second over the internet link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rate {
    /// Download speed.
    pub download_bytes_per_sec: u64,
    /// Upload speed.
    pub upload_bytes_per_sec: u64,
}

/// What passed through the router between two readings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moved {
    /// Bytes received from the internet.
    pub received: u64,
    /// Bytes sent to the internet.
    pub sent: u64,
    /// How much time lies between the readings.
    pub elapsed: Duration,
}

/// The bytes that passed between two readings.
///
/// `None` when the readings are too far apart, not in order, or a counter went down in a way a
/// wrap-around cannot explain (the router restarted).
pub fn moved(previous: &Counters, next: &Counters) -> Option<Moved> {
    let elapsed_ms = next
        .at
        .as_millisecond()
        .checked_sub(previous.at.as_millisecond())?;
    let elapsed_ms = u64::try_from(elapsed_ms).ok().filter(|ms| *ms > 0)?;
    if u128::from(elapsed_ms) > MAX_GAP.as_millis() {
        return None;
    }
    Some(Moved {
        received: bytes_between(previous.received, next.received)?,
        sent: bytes_between(previous.sent, next.sent)?,
        elapsed: Duration::from_millis(elapsed_ms),
    })
}

/// The speed between two readings. `None` in the same cases as [`moved`].
pub fn rate(previous: &Counters, next: &Counters) -> Option<Rate> {
    let passed = moved(previous, next)?;
    let elapsed_ms = u64::try_from(passed.elapsed.as_millis()).ok()?;
    Some(Rate {
        download_bytes_per_sec: per_second(passed.received, elapsed_ms),
        upload_bytes_per_sec: per_second(passed.sent, elapsed_ms),
    })
}

/// How many bytes passed between two readings of one counter.
///
/// A drop is a wrap-around when the old value was in the top half of the 32-bit range and the
/// new one is a valid 32-bit value. Any other drop is a reset.
fn bytes_between(previous: u64, next: u64) -> Option<u64> {
    if next >= previous {
        return Some(next - previous);
    }
    let wrapped = (COUNTER_WRAP / 2..COUNTER_WRAP).contains(&previous) && next < COUNTER_WRAP;
    wrapped.then(|| COUNTER_WRAP - previous + next)
}

fn per_second(bytes: u64, elapsed_ms: u64) -> u64 {
    u64::try_from(u128::from(bytes) * 1000 / u128::from(elapsed_ms)).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: i64, received: u64, sent: u64) -> Counters {
        Counters {
            received,
            sent,
            at: Timestamp::from_millisecond(ms).unwrap(),
        }
    }

    #[test]
    fn works_out_bytes_per_second() {
        let speed = rate(&at(0, 1_000, 100), &at(10_000, 2_001_000, 50_100)).unwrap();
        assert_eq!(speed.download_bytes_per_sec, 200_000);
        assert_eq!(speed.upload_bytes_per_sec, 5_000);
    }

    #[test]
    fn reports_the_bytes_and_the_time_between_two_readings() {
        let passed = moved(&at(0, 1_000, 100), &at(10_000, 2_001_000, 50_100)).unwrap();
        assert_eq!(passed.received, 2_000_000);
        assert_eq!(passed.sent, 50_000);
        assert_eq!(passed.elapsed, Duration::from_secs(10));
        assert_eq!(moved(&at(0, 5_000, 0), &at(1_000, 100, 0)), None);
    }

    #[test]
    fn handles_readings_that_are_not_a_whole_number_of_seconds_apart() {
        let speed = rate(&at(0, 0, 0), &at(2_500, 5_000, 0)).unwrap();
        assert_eq!(speed.download_bytes_per_sec, 2_000);
        assert_eq!(speed.upload_bytes_per_sec, 0);
    }

    #[test]
    fn carries_on_across_a_32_bit_wrap() {
        let before = 4_294_967_000;
        let speed = rate(&at(0, before, 0), &at(1_000, 704, 0)).unwrap();
        assert_eq!(
            speed.download_bytes_per_sec, 1_000,
            "296 bytes to the wrap plus 704"
        );
    }

    #[test]
    fn treats_a_drop_from_a_small_value_as_a_restart() {
        assert_eq!(rate(&at(0, 5_000, 0), &at(1_000, 100, 0)), None);
        assert_eq!(rate(&at(0, 0, 5_000), &at(1_000, 0, 100)), None);
    }

    #[test]
    fn treats_a_drop_of_a_wide_counter_as_a_restart() {
        // Above 32 bits the counter is not wrapping at 2^32.
        assert_eq!(rate(&at(0, 1 << 40, 0), &at(1_000, 5, 0)), None);
    }

    #[test]
    fn gives_nothing_when_the_readings_are_out_of_order_equal_or_far_apart() {
        assert_eq!(rate(&at(5_000, 0, 0), &at(1_000, 10, 10)), None);
        assert_eq!(rate(&at(1_000, 0, 0), &at(1_000, 10, 10)), None);
        assert!(rate(&at(0, 0, 0), &at(5 * 60 * 1000, 10, 10)).is_some());
        assert_eq!(rate(&at(0, 0, 0), &at(5 * 60 * 1000 + 1, 10, 10)), None);
    }

    #[test]
    fn does_not_overflow_on_huge_counters() {
        let speed = rate(&at(0, 0, 0), &at(1, u64::MAX, u64::MAX)).unwrap();
        assert_eq!(speed.download_bytes_per_sec, u64::MAX);
    }
}
