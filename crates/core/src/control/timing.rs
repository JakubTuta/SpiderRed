//! When a rule applies: always, until a moment, or on some days between two times of day.

use jiff::civil::Weekday;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::api::RuleTiming;

/// Minutes in a day. A weekly rule may end at this minute, which is midnight.
pub const MINUTES_PER_DAY: u16 = 1440;

/// All seven days as bits (Monday is 1, Sunday is 64).
pub const ALL_DAYS: u8 = 0b0111_1111;

/// How a rule's timing can be wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TimingError {
    /// A weekly rule with no day.
    #[error("Pick at least one day.")]
    NoDays,
    /// A weekly rule with a bit beyond Sunday.
    #[error("Pick days of the week.")]
    UnknownDay,
    /// A time of day that does not exist.
    #[error("Pick a time between 00:00 and 24:00.")]
    BadTime,
    /// A weekly rule that starts and ends at the same time.
    #[error("The start and the end must be different times.")]
    EmptyWindow,
    /// An end in the past.
    #[error("Pick an end in the future.")]
    InPast,
}

/// Whether `timing` says the rule applies at `now`. The days and times of a weekly rule are the
/// ones on the wall clock of `zone`, so a rule for 22:00 stays at 22:00 when the clocks change.
pub fn is_active(timing: &RuleTiming, now: Timestamp, zone: &TimeZone) -> bool {
    match timing {
        RuleTiming::Always => true,
        RuleTiming::Until { until } => now < *until,
        RuleTiming::Weekly {
            days,
            start_minute,
            end_minute,
        } => {
            let local = now.to_zoned(zone.clone());
            let minute = u16::try_from(i32::from(local.hour()) * 60 + i32::from(local.minute()))
                .unwrap_or(0);
            let today = day_bit(local.weekday());
            let yesterday = day_bit(local.weekday().previous());
            if start_minute < end_minute {
                days & today != 0 && minute >= *start_minute && minute < *end_minute
            } else {
                // The window runs over midnight: its first part belongs to the day it started
                // on, its second part to the day after.
                (days & today != 0 && minute >= *start_minute)
                    || (days & yesterday != 0 && minute < *end_minute)
            }
        }
    }
}

/// Checks a timing that comes from a person.
pub fn validate(timing: &RuleTiming, now: Timestamp) -> Result<(), TimingError> {
    match timing {
        RuleTiming::Always => Ok(()),
        RuleTiming::Until { until } => {
            if *until > now {
                Ok(())
            } else {
                Err(TimingError::InPast)
            }
        }
        RuleTiming::Weekly {
            days,
            start_minute,
            end_minute,
        } => {
            if *days == 0 {
                Err(TimingError::NoDays)
            } else if days & !ALL_DAYS != 0 {
                Err(TimingError::UnknownDay)
            } else if *start_minute >= MINUTES_PER_DAY
                || *end_minute == 0
                || *end_minute > MINUTES_PER_DAY
            {
                Err(TimingError::BadTime)
            } else if start_minute == end_minute {
                Err(TimingError::EmptyWindow)
            } else {
                Ok(())
            }
        }
    }
}

/// The next midnight on the wall clock of `zone`: the end of "until tomorrow". A change of the
/// clock can make today longer or shorter, and this still lands on midnight.
pub fn next_midnight(now: Timestamp, zone: &TimeZone) -> Timestamp {
    let local = now.to_zoned(zone.clone());
    local
        .date()
        .tomorrow()
        .ok()
        .and_then(|day| day.to_zoned(zone.clone()).ok())
        .map_or_else(
            // Only reached at the very end of the calendar.
            || {
                now.checked_add(SignedDuration::from_hours(24))
                    .unwrap_or(now)
            },
            |midnight| midnight.timestamp(),
        )
}

/// `now` plus a number of minutes.
pub fn in_minutes(now: Timestamp, minutes: i64) -> Timestamp {
    now.checked_add(SignedDuration::from_mins(minutes))
        .unwrap_or(Timestamp::MAX)
}

const fn day_bit(day: Weekday) -> u8 {
    1 << day.to_monday_zero_offset()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn warsaw() -> TimeZone {
        TimeZone::get("Europe/Warsaw").unwrap()
    }

    const MON: u8 = 1;
    const TUE: u8 = 2;
    const FRI: u8 = 16;
    const SAT: u8 = 32;
    const SUN: u8 = 64;

    fn weekly(days: u8, start: u16, end: u16) -> RuleTiming {
        RuleTiming::Weekly {
            days,
            start_minute: start,
            end_minute: end,
        }
    }

    #[test]
    fn always_applies_at_any_time() {
        assert!(is_active(
            &RuleTiming::Always,
            at("2026-12-03T10:00:00Z"),
            &TimeZone::UTC
        ));
    }

    #[test]
    fn stops_applying_at_the_moment_it_ends() {
        let timing = RuleTiming::Until {
            until: at("2026-12-03T10:00:00Z"),
        };
        assert!(is_active(
            &timing,
            at("2026-12-03T09:59:59Z"),
            &TimeZone::UTC
        ));
        assert!(!is_active(
            &timing,
            at("2026-12-03T10:00:00Z"),
            &TimeZone::UTC
        ));
    }

    #[test]
    fn applies_inside_a_same_day_window_only() {
        // 2026-12-04 is a Friday. 16:00 to 18:00.
        let timing = weekly(FRI, 16 * 60, 18 * 60);
        let zone = TimeZone::UTC;
        assert!(!is_active(&timing, at("2026-12-04T15:59:00Z"), &zone));
        assert!(is_active(&timing, at("2026-12-04T16:00:00Z"), &zone));
        assert!(is_active(&timing, at("2026-12-04T17:59:00Z"), &zone));
        assert!(!is_active(&timing, at("2026-12-04T18:00:00Z"), &zone));
        // The day before is a Thursday.
        assert!(!is_active(&timing, at("2026-12-03T17:00:00Z"), &zone));
    }

    #[test]
    fn a_window_over_midnight_belongs_to_the_day_it_started_on() {
        // Friday 22:00 to 07:00 on Saturday.
        let timing = weekly(FRI, 22 * 60, 7 * 60);
        let zone = TimeZone::UTC;
        assert!(!is_active(&timing, at("2026-12-04T21:59:00Z"), &zone));
        assert!(is_active(&timing, at("2026-12-04T22:00:00Z"), &zone));
        assert!(is_active(&timing, at("2026-12-05T00:30:00Z"), &zone));
        assert!(is_active(&timing, at("2026-12-05T06:59:00Z"), &zone));
        assert!(!is_active(&timing, at("2026-12-05T07:00:00Z"), &zone));
        // Saturday evening is not part of it, and neither is Friday morning.
        assert!(!is_active(&timing, at("2026-12-05T23:00:00Z"), &zone));
        assert!(!is_active(&timing, at("2026-12-04T06:00:00Z"), &zone));
    }

    #[test]
    fn a_window_over_midnight_on_sunday_runs_into_monday() {
        let timing = weekly(SUN, 23 * 60, 60);
        let zone = TimeZone::UTC;
        // 2026-12-06 is a Sunday.
        assert!(is_active(&timing, at("2026-12-06T23:30:00Z"), &zone));
        assert!(is_active(&timing, at("2026-12-07T00:30:00Z"), &zone));
        assert!(!is_active(&timing, at("2026-12-07T01:00:00Z"), &zone));
    }

    #[test]
    fn a_whole_day_window_ends_at_midnight() {
        let timing = weekly(SAT | SUN, 0, MINUTES_PER_DAY);
        let zone = TimeZone::UTC;
        assert!(is_active(&timing, at("2026-12-05T00:00:00Z"), &zone));
        assert!(is_active(&timing, at("2026-12-06T23:59:00Z"), &zone));
        assert!(!is_active(&timing, at("2026-12-07T00:00:00Z"), &zone));
        assert!(!is_active(&timing, at("2026-12-04T23:59:00Z"), &zone));
    }

    #[test]
    fn follows_the_wall_clock_of_the_time_zone() {
        // 21:30 UTC on Monday is 22:30 in Warsaw in winter.
        let timing = weekly(MON, 22 * 60, MINUTES_PER_DAY);
        assert!(is_active(&timing, at("2026-12-07T21:30:00Z"), &warsaw()));
        assert!(!is_active(
            &timing,
            at("2026-12-07T21:30:00Z"),
            &TimeZone::UTC
        ));
    }

    #[test]
    fn keeps_the_same_wall_clock_time_when_the_clocks_change() {
        // Summer time starts on 2026-03-29 in Warsaw: 22:00 local is 20:00 UTC after it, and
        // 21:00 UTC before it.
        let timing = weekly(ALL_DAYS, 22 * 60, 22 * 60 + 30);
        let zone = warsaw();
        assert!(is_active(&timing, at("2026-03-28T21:10:00Z"), &zone));
        assert!(!is_active(&timing, at("2026-03-29T21:10:00Z"), &zone));
        assert!(is_active(&timing, at("2026-03-29T20:10:00Z"), &zone));
    }

    #[test]
    fn finds_the_next_midnight_also_on_a_day_of_a_clock_change() {
        let zone = warsaw();
        // Winter: midnight local is 23:00 UTC the evening before.
        assert_eq!(
            next_midnight(at("2026-12-03T10:00:00Z"), &zone),
            at("2026-12-03T23:00:00Z")
        );
        // The day summer time starts has only 23 hours: the next midnight is 22:00 UTC.
        assert_eq!(
            next_midnight(at("2026-03-29T10:00:00Z"), &zone),
            at("2026-03-29T22:00:00Z")
        );
        // The day it ends has 25 hours: the next midnight is 23:00 UTC.
        assert_eq!(
            next_midnight(at("2026-10-25T10:00:00Z"), &zone),
            at("2026-10-25T23:00:00Z")
        );
    }

    #[test]
    fn accepts_good_timings_and_names_the_bad_ones() {
        let now = at("2026-12-03T10:00:00Z");
        assert_eq!(validate(&RuleTiming::Always, now), Ok(()));
        assert_eq!(
            validate(&RuleTiming::Until { until: now }, now),
            Err(TimingError::InPast)
        );
        assert_eq!(
            validate(&weekly(MON | TUE, 0, MINUTES_PER_DAY), now),
            Ok(())
        );
        assert_eq!(validate(&weekly(0, 0, 60), now), Err(TimingError::NoDays));
        assert_eq!(
            validate(&weekly(128, 0, 60), now),
            Err(TimingError::UnknownDay)
        );
        assert_eq!(
            validate(&weekly(MON, 1440, 60), now),
            Err(TimingError::BadTime)
        );
        assert_eq!(validate(&weekly(MON, 0, 0), now), Err(TimingError::BadTime));
        assert_eq!(
            validate(&weekly(MON, 0, 1441), now),
            Err(TimingError::BadTime)
        );
        assert_eq!(
            validate(&weekly(MON, 600, 600), now),
            Err(TimingError::EmptyWindow)
        );
    }

    #[test]
    fn adds_minutes_without_overflow() {
        let now = at("2026-12-03T10:00:00Z");
        assert_eq!(in_minutes(now, 15), at("2026-12-03T10:15:00Z"));
        assert!(in_minutes(Timestamp::MAX, 60) >= Timestamp::MAX);
    }
}
