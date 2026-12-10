//! Plain words for numbers: sizes, counts, lists and lengths of time (CLAUDE.md, section 9).
//!
//! The insights and the weekly summary are written here, so they need the same wording as the
//! UI. These functions give the same answers as the ones in `web/src/lib/format.ts`, and the
//! tests below use the same examples as `format.test.ts`. Sizes use 1000 per step, as internet
//! providers do, and are rounded with integers so the answer never depends on the float.

const SIZE_UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

/// A size in plain units: "850 B", "45.2 KB", "1.3 MB", "3.2 GB". One decimal below 100.
pub fn bytes(size: u64) -> String {
    let size = u128::from(size);
    let mut unit = 0;
    let mut divisor: u128 = 1;
    while unit + 1 < SIZE_UNITS.len() && size >= divisor * 1000 {
        divisor *= 1000;
        unit += 1;
    }
    let label = SIZE_UNITS.get(unit).copied().unwrap_or("B");
    if unit == 0 {
        return format!("{size} {label}");
    }
    // Halves go up, as `Math.round` and `toFixed` do in the UI.
    if size >= 100 * divisor {
        let whole = (size * 2 + divisor) / (2 * divisor);
        format!("{whole} {label}")
    } else {
        let tenths = (size * 20 + divisor) / (2 * divisor);
        format!("{}.{} {label}", tenths / 10, tenths % 10)
    }
}

/// A count with its noun: "1 device", "3 devices".
pub(crate) fn plural(count: u64, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

/// A length of time with its two biggest parts, never seconds: "under a minute", "45 minutes",
/// "6 hours 20 minutes", "2 days 3 hours".
pub fn duration(seconds: u64) -> String {
    if seconds == 0 {
        return "no time".to_owned();
    }
    if seconds < MINUTE {
        return "under a minute".to_owned();
    }
    let minutes = (seconds / MINUTE) % 60;
    let hours = (seconds / HOUR) % 24;
    let days = seconds / DAY;
    let (first, second) = if days > 0 {
        (plural(days, "day"), hours)
    } else if hours > 0 {
        (plural(hours, "hour"), minutes)
    } else {
        return plural(minutes, "minute");
    };
    if second == 0 {
        return first;
    }
    let unit = if days > 0 { "hour" } else { "minute" };
    format!("{first} {}", plural(second, unit))
}

/// Names in a sentence: "A", "A and B", "A, B and C". Nothing for no names.
pub fn list<S: AsRef<str>>(names: &[S]) -> String {
    match names {
        [] => String::new(),
        [only] => only.as_ref().to_owned(),
        [rest @ .., last] => {
            let first: Vec<&str> = rest.iter().map(AsRef::as_ref).collect();
            format!("{} and {}", first.join(", "), last.as_ref())
        }
    }
}

/// A change in percent compared with something, in words: "about 40% more than the week
/// before", "about 25% less than the week before", and "about the same as the week before" when
/// nothing changed. The sign picks the word. `per` goes after the amount, for example
/// " per hour", and is usually empty.
pub fn compared(percent: i32, per: &str, reference: &str) -> String {
    match percent {
        0 => format!("about the same{per} as {reference}"),
        ..0 => format!(
            "about {}% less{per} than {reference}",
            percent.unsigned_abs()
        ),
        _ => format!(
            "about {}% more{per} than {reference}",
            percent.unsigned_abs()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_sizes_like_the_ui() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(850), "850 B");
        assert_eq!(bytes(45_200), "45.2 KB");
        assert_eq!(bytes(1_300_000), "1.3 MB");
        assert_eq!(bytes(3_200_000_000), "3.2 GB");
        assert_eq!(bytes(2_500_000_000_000), "2.5 TB");
    }

    #[test]
    fn rounds_halves_up_and_drops_the_decimal_from_one_hundred() {
        assert_eq!(bytes(1_250), "1.3 KB");
        assert_eq!(bytes(99_950), "100.0 KB");
        assert_eq!(bytes(120_000), "120 KB");
        assert_eq!(bytes(999), "999 B");
        assert_eq!(bytes(1_000), "1.0 KB");
        assert_eq!(bytes(u64::MAX), "18446744 TB");
    }

    #[test]
    fn adds_an_s_except_for_one() {
        assert_eq!(plural(1, "device"), "1 device");
        assert_eq!(plural(0, "device"), "0 devices");
        assert_eq!(plural(3, "device"), "3 devices");
    }

    #[test]
    fn writes_time_with_the_two_biggest_parts_and_never_seconds() {
        assert_eq!(duration(0), "no time");
        assert_eq!(duration(20), "under a minute");
        assert_eq!(duration(60), "1 minute");
        assert_eq!(duration(45 * 60), "45 minutes");
        assert_eq!(duration(3600), "1 hour");
        assert_eq!(duration(6 * 3600 + 20 * 60 + 40), "6 hours 20 minutes");
        assert_eq!(duration(2 * 86_400), "2 days");
        assert_eq!(duration(2 * 86_400 + 3 * 3600 + 59 * 60), "2 days 3 hours");
    }

    #[test]
    fn joins_names_with_commas_and_one_and() {
        let none: [&str; 0] = [];
        assert_eq!(list(&none), "");
        assert_eq!(list(&["TV"]), "TV");
        assert_eq!(list(&["TV", "Phone"]), "TV and Phone");
        assert_eq!(
            list(&["TV".to_owned(), "Phone".to_owned(), "Printer".to_owned()]),
            "TV, Phone and Printer"
        );
    }

    #[test]
    fn says_a_change_as_more_or_less() {
        assert_eq!(
            compared(40, "", "the week before"),
            "about 40% more than the week before"
        );
        assert_eq!(
            compared(-25, " per hour", "last week"),
            "about 25% less per hour than last week"
        );
    }

    #[test]
    fn says_about_the_same_and_not_zero_percent_more_when_nothing_changed() {
        assert_eq!(
            compared(0, "", "the week before"),
            "about the same as the week before"
        );
        assert_eq!(
            compared(0, " per hour", "the week before"),
            "about the same per hour as the week before"
        );
    }
}
