//! Whole-home internet use, worked out from the router's byte counters (UPnP, ADR-017).
//!
//! The router counts every byte that crossed the internet link since it started. Two readings
//! some seconds apart give the speed in between.

use std::time::Duration;

use jiff::Timestamp;

/// Readings further apart than this say nothing about the speed now.
pub(crate) const MAX_GAP: Duration = Duration::from_mins(5);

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

/// A wrap-around is taken for one only when the speed it implies is at most this many times the
/// last speed, plus [`WRAP_MARGIN`]. A router that restarts with its counter in the top half of
/// the 32-bit range looks like a wrap, and would show a spike of up to 2 GiB.
const WRAP_GROWTH: u64 = 4;
/// Added to the limit above, so a quiet link that suddenly gets busy is not refused: 50 Mbit/s.
const WRAP_MARGIN: u64 = 6_250_000;
/// No home link is faster than this, so a wrap that implies more is a restart: 10 Gbit/s.
const MAX_BYTES_PER_SEC: u64 = 1_250_000_000;

impl Moved {
    /// The speed over the time between the two readings.
    pub fn rate(&self) -> Rate {
        let elapsed_ms = u64::try_from(self.elapsed.as_millis())
            .unwrap_or(u64::MAX)
            .max(1);
        Rate {
            download_bytes_per_sec: per_second(self.received, elapsed_ms),
            upload_bytes_per_sec: per_second(self.sent, elapsed_ms),
        }
    }
}

/// The bytes that passed between two readings. `last` is the speed measured just before, if
/// there is one: it tells a wrap-around from a restart.
///
/// `None` when the readings are too far apart, not in order, or a counter went down in a way a
/// wrap-around cannot explain (the router restarted).
pub fn moved(previous: &Counters, next: &Counters, last: Option<&Rate>) -> Option<Moved> {
    let elapsed_ms = next
        .at
        .as_millisecond()
        .checked_sub(previous.at.as_millisecond())?;
    let elapsed_ms = u64::try_from(elapsed_ms).ok().filter(|ms| *ms > 0)?;
    if u128::from(elapsed_ms) > MAX_GAP.as_millis() {
        return None;
    }
    Some(Moved {
        received: bytes_between(
            previous.received,
            next.received,
            elapsed_ms,
            last.map(|rate| rate.download_bytes_per_sec),
        )?,
        sent: bytes_between(
            previous.sent,
            next.sent,
            elapsed_ms,
            last.map(|rate| rate.upload_bytes_per_sec),
        )?,
        elapsed: Duration::from_millis(elapsed_ms),
    })
}

/// How many bytes passed between two readings of one counter.
///
/// A drop is a wrap-around when the old value was in the top half of the 32-bit range, the new
/// one is a valid 32-bit value, and the speed it implies is believable. Any other drop is a
/// reset.
fn bytes_between(
    previous: u64,
    next: u64,
    elapsed_ms: u64,
    last_speed: Option<u64>,
) -> Option<u64> {
    if next >= previous {
        return Some(next - previous);
    }
    let wrapped = (COUNTER_WRAP / 2..COUNTER_WRAP).contains(&previous) && next < COUNTER_WRAP;
    if !wrapped {
        return None;
    }
    let bytes = COUNTER_WRAP - previous + next;
    let implied = per_second(bytes, elapsed_ms);
    let limit = last_speed.map_or(MAX_BYTES_PER_SEC, |speed| {
        speed
            .saturating_mul(WRAP_GROWTH)
            .saturating_add(WRAP_MARGIN)
            .min(MAX_BYTES_PER_SEC)
    });
    (implied <= limit).then_some(bytes)
}

fn per_second(bytes: u64, elapsed_ms: u64) -> u64 {
    u64::try_from(u128::from(bytes) * 1000 / u128::from(elapsed_ms)).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The speed between two readings, when nothing is known about the speed before them.
    fn rate(previous: &Counters, next: &Counters) -> Option<Rate> {
        moved(previous, next, None).map(|passed| passed.rate())
    }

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
        let passed = moved(&at(0, 1_000, 100), &at(10_000, 2_001_000, 50_100), None).unwrap();
        assert_eq!(passed.received, 2_000_000);
        assert_eq!(passed.sent, 50_000);
        assert_eq!(passed.elapsed, Duration::from_secs(10));
        assert_eq!(moved(&at(0, 5_000, 0), &at(1_000, 100, 0), None), None);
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

    /// A speed of `bytes_per_sec` in both directions.
    fn speed(bytes_per_sec: u64) -> Rate {
        Rate {
            download_bytes_per_sec: bytes_per_sec,
            upload_bytes_per_sec: bytes_per_sec,
        }
    }

    #[test]
    fn does_not_take_a_restart_for_a_wrap_when_the_speed_would_jump() {
        // The counter was at 3 GiB and is near zero again: a wrap would mean 1 GiB in 10 seconds
        // on a link that was moving 2 MB/s a moment ago.
        let before = at(0, 3 * (1 << 30), 0);
        let after = at(10_000, 100, 0);

        assert_eq!(moved(&before, &after, Some(&speed(2_000_000))), None);
    }

    #[test]
    fn takes_a_wrap_when_the_speed_is_in_line_with_the_last_one() {
        let before = at(0, 4_294_967_000, 0);
        let after = at(1_000, 704, 0);

        let passed = moved(&before, &after, Some(&speed(1_000))).unwrap();

        assert_eq!(passed.received, 1_000);
    }

    #[test]
    fn takes_a_wrap_on_a_fast_link_that_was_fast_a_moment_ago() {
        // 395 MB in 10 seconds, after 38 MB/s.
        let before = at(0, 4_294_000_000, 0);
        let after = at(10_000, 100_000_000, 0);

        assert!(moved(&before, &after, Some(&speed(38_000_000))).is_some());
    }

    #[test]
    fn checks_each_direction_against_its_own_last_speed() {
        let last = Rate {
            download_bytes_per_sec: 38_000_000,
            upload_bytes_per_sec: 1_000,
        };
        // Download wraps as expected. Upload "wraps" into a speed far above the last one.
        let before = at(0, 4_294_000_000, 3 * (1 << 30));
        let after = at(10_000, 100_000_000, 100);

        assert_eq!(moved(&before, &after, Some(&last)), None);
    }

    #[test]
    fn refuses_a_wrap_faster_than_any_home_link_even_without_a_last_speed() {
        // 2.1 GB in one second is more than ten gigabit.
        let before = at(0, 2_200_000_000, 0);
        let after = at(1_000, 10, 0);

        assert_eq!(moved(&before, &after, None), None);
    }

    #[test]
    fn takes_a_wrap_without_a_last_speed_when_it_is_not_absurd() {
        let before = at(0, 4_294_967_000, 0);
        let after = at(1_000, 704, 0);

        assert!(moved(&before, &after, None).is_some());
    }

    #[test]
    fn does_not_overflow_on_huge_counters() {
        let speed = rate(&at(0, 0, 0), &at(1, u64::MAX, u64::MAX)).unwrap();
        assert_eq!(speed.download_bytes_per_sec, u64::MAX);
    }
}
