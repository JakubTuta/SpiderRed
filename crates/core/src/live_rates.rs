//! How fast this PC moves data, from two readings of the adapter counters (ADR-040).

use std::collections::VecDeque;
use std::time::Duration;

use crate::api::{LivePoint, Speed};
use crate::net_source::AdapterCounters;

/// Two readings closer than this say nothing: the answer would be mostly rounding.
const SHORTEST_GAP: Duration = Duration::from_millis(100);

/// Turns a stream of counter readings into speeds. The caller says how much time passed between
/// readings, so this needs no clock.
#[derive(Debug, Default)]
pub struct SpeedReader {
    /// The reading the next speed is measured from, and the time that has passed since it.
    baseline: Option<(AdapterCounters, Duration)>,
}

impl SpeedReader {
    /// A reader that has seen nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes the counters read `elapsed` after the previous call and returns the speed since the
    /// reading before.
    ///
    /// `None` for the first reading, for a reading with no adapter (this PC is offline), when the
    /// PC switched to another adapter, when a counter went down (the adapter was reset), and
    /// when the readings are too close together. Each of these starts counting again from here,
    /// except the last, which waits for a longer gap.
    pub fn push(&mut self, counters: Option<AdapterCounters>, elapsed: Duration) -> Option<Speed> {
        let Some(counters) = counters else {
            self.baseline = None;
            return None;
        };
        let Some((before, since)) = self.baseline else {
            self.baseline = Some((counters, Duration::ZERO));
            return None;
        };
        let gap = since.saturating_add(elapsed);
        if gap < SHORTEST_GAP {
            // Too soon to say anything: keep the old reading, so the next one measures longer.
            self.baseline = Some((before, gap));
            return None;
        }
        self.baseline = Some((counters, Duration::ZERO));
        if counters.interface_index != before.interface_index {
            return None;
        }
        let received = counters.received_bytes.checked_sub(before.received_bytes)?;
        let sent = counters.sent_bytes.checked_sub(before.sent_bytes)?;
        Some(Speed {
            download_bytes_per_sec: per_second(received, gap),
            upload_bytes_per_sec: per_second(sent, gap),
        })
    }
}

/// `bytes` moved in `gap`, as bytes per second.
fn per_second(bytes: u64, gap: Duration) -> u64 {
    let millis = gap.as_millis().max(1);
    u64::try_from(u128::from(bytes) * 1000 / millis).unwrap_or(u64::MAX)
}

/// The last points of the live chart, oldest first. Only in memory.
#[derive(Debug)]
pub struct LiveRing {
    points: VecDeque<LivePoint>,
    capacity: usize,
}

impl LiveRing {
    /// A ring that keeps the newest `capacity` points.
    pub fn new(capacity: usize) -> Self {
        Self {
            points: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    /// Adds a point and forgets the oldest one when the ring is full.
    pub fn push(&mut self, point: LivePoint) {
        if self.points.len() >= self.capacity {
            self.points.pop_front();
        }
        self.points.push_back(point);
    }

    /// Everything kept, oldest first.
    pub fn points(&self) -> Vec<LivePoint> {
        self.points.iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::*;

    fn counters(received: u64, sent: u64) -> AdapterCounters {
        AdapterCounters {
            interface_index: 7,
            received_bytes: received,
            sent_bytes: sent,
            receive_errors: 0,
            receive_discards: 0,
            send_errors: 0,
            send_discards: 0,
        }
    }

    const TWO_SECONDS: Duration = Duration::from_secs(2);

    #[test]
    fn says_nothing_for_the_first_reading_and_then_the_speed() {
        let mut reader = SpeedReader::new();
        assert_eq!(
            reader.push(Some(counters(1_000, 100)), Duration::ZERO),
            None
        );
        let speed = reader.push(Some(counters(5_000, 300)), TWO_SECONDS);
        assert_eq!(
            speed,
            Some(Speed {
                download_bytes_per_sec: 2_000,
                upload_bytes_per_sec: 100,
            })
        );
    }

    #[test]
    fn measures_from_the_reading_before_not_from_the_start() {
        let mut reader = SpeedReader::new();
        reader.push(Some(counters(0, 0)), Duration::ZERO);
        reader.push(Some(counters(10_000, 0)), TWO_SECONDS);
        let speed = reader.push(Some(counters(10_000, 0)), TWO_SECONDS);
        assert_eq!(
            speed,
            Some(Speed {
                download_bytes_per_sec: 0,
                upload_bytes_per_sec: 0,
            })
        );
    }

    #[test]
    fn starts_again_when_a_counter_goes_down() {
        let mut reader = SpeedReader::new();
        reader.push(Some(counters(9_000, 9_000)), Duration::ZERO);
        assert_eq!(reader.push(Some(counters(100, 100)), TWO_SECONDS), None);
        let speed = reader.push(Some(counters(2_100, 100)), TWO_SECONDS);
        assert_eq!(speed.map(|s| s.download_bytes_per_sec), Some(1_000));
    }

    #[test]
    fn starts_again_on_another_adapter() {
        let mut reader = SpeedReader::new();
        reader.push(Some(counters(1_000, 0)), Duration::ZERO);
        let mut other = counters(900_000, 0);
        other.interface_index = 9;
        assert_eq!(reader.push(Some(other), TWO_SECONDS), None);
        let mut next = counters(902_000, 0);
        next.interface_index = 9;
        let speed = reader.push(Some(next), TWO_SECONDS);
        assert_eq!(speed.map(|s| s.download_bytes_per_sec), Some(1_000));
    }

    #[test]
    fn forgets_what_it_knew_while_there_is_no_adapter() {
        let mut reader = SpeedReader::new();
        reader.push(Some(counters(1_000, 0)), Duration::ZERO);
        assert_eq!(reader.push(None, TWO_SECONDS), None);
        // The first reading after the gap only starts counting.
        assert_eq!(reader.push(Some(counters(1_000_000, 0)), TWO_SECONDS), None);
    }

    #[test]
    fn waits_for_a_longer_gap_when_two_readings_come_too_close() {
        let mut reader = SpeedReader::new();
        reader.push(Some(counters(0, 0)), Duration::ZERO);
        assert_eq!(
            reader.push(Some(counters(500, 0)), Duration::from_millis(10)),
            None
        );
        // The 10 ms count: 1 000 bytes in 1 010 ms is 990 bytes a second.
        let speed = reader.push(Some(counters(1_000, 0)), Duration::from_millis(1_000));
        assert_eq!(speed.map(|s| s.download_bytes_per_sec), Some(990));
    }

    #[test]
    fn does_not_overflow_on_huge_counters() {
        let mut reader = SpeedReader::new();
        reader.push(Some(counters(0, 0)), Duration::ZERO);
        let speed = reader.push(
            Some(counters(u64::MAX, u64::MAX)),
            Duration::from_millis(150),
        );
        assert_eq!(
            speed,
            Some(Speed {
                download_bytes_per_sec: u64::MAX,
                upload_bytes_per_sec: u64::MAX,
            })
        );
    }

    fn point(second: i64) -> LivePoint {
        LivePoint {
            at: Timestamp::from_second(second).expect("a valid time"),
            this_pc: Speed {
                download_bytes_per_sec: 0,
                upload_bytes_per_sec: 0,
            },
            whole_home: None,
        }
    }

    #[test]
    fn keeps_only_the_newest_points() {
        let mut ring = LiveRing::new(3);
        for second in 1..=5 {
            ring.push(point(second));
        }
        let kept: Vec<i64> = ring.points().iter().map(|p| p.at.as_second()).collect();
        assert_eq!(kept, [3, 4, 5]);
    }
}
