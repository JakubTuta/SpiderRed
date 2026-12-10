//! The crash-loop guard (ADR-030): if the helper stopped without warning twice in ten minutes,
//! it starts with blocking paused, so a rule that goes wrong cannot keep cutting the network.

use jiff::{SignedDuration, Timestamp};

/// How far back an unclean start counts.
pub(crate) const WINDOW: SignedDuration = SignedDuration::from_mins(10);

/// How many unclean starts inside the window trip the guard.
pub const LIMIT: usize = 2;

/// Whether blocking must start paused, given the times of the starts that followed a stop
/// without warning.
pub fn tripped(unclean_starts: &[Timestamp], now: Timestamp) -> bool {
    unclean_starts
        .iter()
        .filter(|at| {
            let age = now.duration_since(**at);
            !age.is_negative() && age <= WINDOW
        })
        .count()
        >= LIMIT
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn trips_on_two_unclean_starts_within_ten_minutes() {
        let starts = [at("2026-12-03T10:00:00Z"), at("2026-12-03T10:05:00Z")];
        assert!(tripped(&starts, at("2026-12-03T10:06:00Z")));
    }

    #[test]
    fn stays_quiet_on_one_unclean_start() {
        assert!(!tripped(
            &[at("2026-12-03T10:05:00Z")],
            at("2026-12-03T10:06:00Z")
        ));
        assert!(!tripped(&[], at("2026-12-03T10:06:00Z")));
    }

    #[test]
    fn forgets_starts_older_than_ten_minutes() {
        let starts = [at("2026-12-03T09:00:00Z"), at("2026-12-03T10:05:00Z")];
        assert!(!tripped(&starts, at("2026-12-03T10:06:00Z")));
        let edge = [at("2026-12-03T09:56:00Z"), at("2026-12-03T10:05:00Z")];
        assert!(tripped(&edge, at("2026-12-03T10:06:00Z")));
    }

    #[test]
    fn ignores_starts_in_the_future() {
        // A clock that was set back must not trip the guard on its own.
        let starts = [at("2026-12-03T11:00:00Z"), at("2026-12-03T11:01:00Z")];
        assert!(!tripped(&starts, at("2026-12-03T10:06:00Z")));
    }
}
