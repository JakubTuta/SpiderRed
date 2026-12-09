//! The time zone that days of history, schedules and "this week" follow.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use jiff::tz::TimeZone;

type Detect = fn() -> Result<TimeZone, jiff::Error>;

/// Tells which time zone this PC is in. The real one is asked every time, so a service that runs
/// for weeks follows a change of the zone (jiff keeps the answer for five minutes). A test fixes
/// it by hand.
#[derive(Clone)]
pub struct Zone {
    source: Source,
    /// Set after the zone could not be read, so the warning comes once and not at every call.
    warned: Arc<AtomicBool>,
}

#[derive(Clone)]
enum Source {
    Fixed(TimeZone),
    Detect(Detect),
}

impl Zone {
    /// The time zone of this PC, read again at every call. When it cannot be read, UTC is used
    /// and a warning is logged, because midnight and schedules are then off by the offset.
    #[must_use]
    pub fn system() -> Self {
        Self::detecting(TimeZone::try_system)
    }

    /// Always `zone`. For tests.
    #[must_use]
    pub fn fixed(zone: TimeZone) -> Self {
        Self::from_source(Source::Fixed(zone))
    }

    fn detecting(detect: Detect) -> Self {
        Self::from_source(Source::Detect(detect))
    }

    fn from_source(source: Source) -> Self {
        Self {
            source,
            warned: Arc::new(AtomicBool::new(false)),
        }
    }

    /// The time zone now.
    #[must_use]
    pub fn get(&self) -> TimeZone {
        match &self.source {
            Source::Fixed(zone) => zone.clone(),
            Source::Detect(detect) => match detect() {
                Ok(zone) => {
                    self.warned.store(false, Ordering::Relaxed);
                    zone
                }
                Err(error) => {
                    if !self.warned.swap(true, Ordering::Relaxed) {
                        tracing::warn!(%error, "could not read the time zone of this PC, using UTC");
                    }
                    TimeZone::UTC
                }
            },
        }
    }
}

impl From<TimeZone> for Zone {
    fn from(zone: TimeZone) -> Self {
        Self::fixed(zone)
    }
}

impl fmt::Debug for Zone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Zone")
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU8;

    use super::*;

    fn named(name: &str) -> TimeZone {
        TimeZone::get(name).unwrap()
    }

    #[test]
    fn keeps_a_fixed_zone() {
        let zone = Zone::fixed(named("Europe/Warsaw"));
        assert_eq!(zone.get().iana_name(), Some("Europe/Warsaw"));
        assert_eq!(zone.get().iana_name(), Some("Europe/Warsaw"));
    }

    #[test]
    fn follows_the_zone_when_the_pc_changes_it() {
        static CURRENT: AtomicU8 = AtomicU8::new(0);
        fn detect() -> Result<TimeZone, jiff::Error> {
            match CURRENT.load(Ordering::SeqCst) {
                0 => TimeZone::get("Europe/Warsaw"),
                _ => TimeZone::get("America/New_York"),
            }
        }
        let zone = Zone::detecting(detect);
        assert_eq!(zone.get().iana_name(), Some("Europe/Warsaw"));

        CURRENT.store(1, Ordering::SeqCst);

        assert_eq!(zone.get().iana_name(), Some("America/New_York"));
    }

    #[test]
    fn uses_utc_and_warns_once_when_the_zone_cannot_be_read() {
        fn detect() -> Result<TimeZone, jiff::Error> {
            TimeZone::get("Nowhere/Land")
        }
        let zone = Zone::detecting(detect);

        assert_eq!(zone.get(), TimeZone::UTC);
        assert!(zone.warned.load(Ordering::Relaxed));
        assert_eq!(zone.get(), TimeZone::UTC);
    }

    #[test]
    fn warns_again_after_a_good_read_between_two_failures() {
        static FAIL: AtomicBool = AtomicBool::new(true);
        fn detect() -> Result<TimeZone, jiff::Error> {
            if FAIL.load(Ordering::SeqCst) {
                TimeZone::get("Nowhere/Land")
            } else {
                TimeZone::get("Europe/Warsaw")
            }
        }
        let zone = Zone::detecting(detect);
        let _ = zone.get();
        FAIL.store(false, Ordering::SeqCst);
        let _ = zone.get();
        assert!(!zone.warned.load(Ordering::Relaxed));

        FAIL.store(true, Ordering::SeqCst);
        let _ = zone.get();

        assert!(zone.warned.load(Ordering::Relaxed));
    }
}
