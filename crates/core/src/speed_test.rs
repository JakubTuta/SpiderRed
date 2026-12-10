//! The speed test (ADR-042): how the steps are sized, what a result may hold, and what it means
//! in words. Pure: the desktop app moves the data and keeps the clock.

use std::time::Duration;

use jiff::Timestamp;

use crate::api::{NewSpeedTest, SpeedTestResult};

/// The first step moves this many bytes. It is small, so a slow link answers fast.
pub const FIRST_STEP_BYTES: u64 = 100_000;

/// No single step moves more than this.
pub const LARGEST_STEP_BYTES: u64 = 25_000_000;

/// Each direction moves at most this many bytes in all, so one test costs at most 200 MB.
pub const DIRECTION_CAP_BYTES: u64 = 100_000_000;

/// How long a step should take, so it is long enough to measure and short enough to finish.
const TARGET_STEP: Duration = Duration::from_secs(2);

/// A step shorter than this says more about the first packets than about the link.
const LONG_ENOUGH: Duration = Duration::from_millis(250);

/// A result above this is a measuring error (100 Gbit/s).
const MAX_MBPS: f64 = 100_000.0;

/// A round trip above this is a measuring error (one minute).
const MAX_LATENCY_MS: f64 = 60_000.0;

/// How many tests are kept. Older ones are deleted.
pub const KEPT: u32 = 500;

/// A video in HD needs about this many megabits per second.
const HD_VIDEO_MBPS: f64 = 5.0;

/// A video in 4K needs about this many megabits per second.
const UHD_VIDEO_MBPS: f64 = 25.0;

/// A video call needs about this many megabits per second each way.
const CALL_MBPS: f64 = 3.0;

/// How long a round trip can take before games and calls feel it.
const SLOW_REACTION_MS: f64 = 100.0;

/// Megabits per second for `bytes` moved in `elapsed`. Zero when no time passed.
#[allow(
    clippy::cast_precision_loss,
    reason = "byte counts of a test stay far below 2^52"
)]
pub fn mbps(bytes: u64, elapsed: Duration) -> f64 {
    let seconds = elapsed.as_secs_f64();
    if seconds <= 0.0 {
        return 0.0;
    }
    bytes as f64 * 8.0 / seconds / 1_000_000.0
}

/// How many bytes the next step moves, given the last one. It aims at a step of about two
/// seconds on this link: a slow link gets small steps, and a fast one gets big ones.
/// Never less than the last step and never more than [`LARGEST_STEP_BYTES`].
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the size is clamped to a few million before it is converted back"
)]
pub fn next_step_bytes(last_bytes: u64, last_took: Duration) -> u64 {
    let seconds = last_took.as_secs_f64().max(0.001);
    let per_second = last_bytes as f64 / seconds;
    let aimed = (per_second * TARGET_STEP.as_secs_f64()).min(LARGEST_STEP_BYTES as f64) as u64;
    aimed.clamp(last_bytes.min(LARGEST_STEP_BYTES), LARGEST_STEP_BYTES)
}

/// The speed of a direction from its steps, as `(bytes, time)` pairs: the best of the steps that
/// were long enough to measure, or the last step when none was. `None` without steps.
pub fn best_mbps(steps: &[(u64, Duration)]) -> Option<f64> {
    let long: Vec<f64> = steps
        .iter()
        .filter(|(_, took)| *took >= LONG_ENOUGH)
        .map(|&(bytes, took)| mbps(bytes, took))
        .collect();
    if long.is_empty() {
        return steps.last().map(|&(bytes, took)| mbps(bytes, took));
    }
    long.into_iter().reduce(f64::max)
}

/// The middle value of `values`, or `None` when there are none.
pub fn median(values: &[f64]) -> Option<f64> {
    let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    if sorted.is_empty() {
        None
    } else if sorted.len() % 2 == 1 {
        sorted.get(middle).copied()
    } else {
        Some((sorted.get(middle.checked_sub(1)?)? + sorted.get(middle)?) / 2.0)
    }
}

/// Why a result was refused, in words for the person.
pub fn validate(test: &NewSpeedTest) -> Result<(), &'static str> {
    let speed_ok = |mbps: f64| mbps.is_finite() && (0.0..=MAX_MBPS).contains(&mbps);
    if !speed_ok(test.download_mbps) || !speed_ok(test.upload_mbps) {
        return Err("The speeds must be between 0 and 100,000 megabits per second.");
    }
    if !test.latency_ms.is_finite() || !(0.0..=MAX_LATENCY_MS).contains(&test.latency_ms) {
        return Err("The round trip time must be between 0 and 60,000 milliseconds.");
    }
    if let Some(server) = &test.server
        && clean_place(server).is_none()
    {
        return Err("The server place must be 1 to 8 letters or digits.");
    }
    Ok(())
}

/// The place of a test server, when `text` is a short code such as `WAW`. Anything else is not
/// shown to the person, so the server cannot make the app show its own words.
pub fn clean_place(text: &str) -> Option<String> {
    let fits = (1..=8).contains(&text.len()) && text.chars().all(|c| c.is_ascii_alphanumeric());
    fits.then(|| text.to_owned())
}

/// The result that goes with a test that ended at `at`.
pub fn result(at: Timestamp, test: NewSpeedTest) -> SpeedTestResult {
    SpeedTestResult {
        at,
        summary: summary(test.download_mbps, test.upload_mbps, test.latency_ms),
        download_mbps: test.download_mbps,
        upload_mbps: test.upload_mbps,
        latency_ms: test.latency_ms,
        server: test.server,
    }
}

/// What a result means for the person.
pub fn summary(download_mbps: f64, upload_mbps: f64, latency_ms: f64) -> String {
    let mut text = if download_mbps < CALL_MBPS {
        "Slow. Web pages load, but video may stop and start.".to_owned()
    } else if download_mbps < HD_VIDEO_MBPS {
        "Enough for web pages and a video call. Video in HD may stop and start.".to_owned()
    } else if download_mbps < UHD_VIDEO_MBPS {
        let screens = count_of(download_mbps, HD_VIDEO_MBPS);
        format!("Good for video in HD on {}.", screens_text(screens))
    } else {
        let screens = count_of(download_mbps, UHD_VIDEO_MBPS);
        format!("Good for video in 4K on {}.", screens_text(screens))
    };
    if upload_mbps < CALL_MBPS {
        text.push_str(" Sending is slow, so video calls and big uploads may struggle.");
    }
    if latency_ms >= SLOW_REACTION_MS {
        text.push_str(" The connection is slow to react, which hurts games and calls.");
    }
    text
}

/// How many whole `each` fit in `total`, at least one.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a speed below 100,000 divided by 5 or more fits a u32"
)]
fn count_of(total: f64, each: f64) -> u32 {
    ((total / each).floor() as u32).max(1)
}

fn screens_text(count: u32) -> String {
    if count == 1 {
        "one screen".to_owned()
    } else {
        format!("{count} screens at once")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test(download: f64, upload: f64, latency: f64, server: Option<&str>) -> NewSpeedTest {
        NewSpeedTest {
            download_mbps: download,
            upload_mbps: upload,
            latency_ms: latency,
            server: server.map(str::to_owned),
        }
    }

    fn near(left: f64, right: f64) -> bool {
        (left - right).abs() < 1e-6
    }

    #[test]
    fn counts_megabits_from_bytes_and_time() {
        assert!(near(mbps(12_500_000, Duration::from_secs(1)), 100.0));
        assert!(near(mbps(1_250_000, Duration::from_millis(500)), 20.0));
        assert!(near(mbps(1_000, Duration::ZERO), 0.0));
    }

    #[test]
    fn aims_the_next_step_at_two_seconds_on_this_link() {
        // 1 MB in half a second is 2 MB per second, so 4 MB lasts two seconds.
        assert_eq!(
            next_step_bytes(1_000_000, Duration::from_millis(500)),
            4_000_000
        );
    }

    #[test]
    fn never_asks_for_more_than_the_largest_step() {
        assert_eq!(
            next_step_bytes(25_000_000, Duration::from_millis(100)),
            LARGEST_STEP_BYTES
        );
    }

    #[test]
    fn does_not_shrink_the_step_when_the_link_is_slow() {
        // 100 kB in 5 seconds is 20 kB per second: aimed at 40 kB, kept at 100 kB.
        assert_eq!(next_step_bytes(100_000, Duration::from_secs(5)), 100_000);
    }

    #[test]
    fn takes_the_best_of_the_steps_that_were_long_enough() {
        let steps = [
            // Short: 50 ms for 100 kB reads as 16 Mbit/s but is only the first packets.
            (100_000, Duration::from_millis(50)),
            (5_000_000, Duration::from_secs(1)),
            (10_000_000, Duration::from_secs(1)),
        ];
        assert!(near(best_mbps(&steps).unwrap(), 80.0));
    }

    #[test]
    fn falls_back_to_the_last_step_when_every_step_was_short() {
        let steps = [
            (100_000, Duration::from_millis(20)),
            (25_000_000, Duration::from_millis(200)),
        ];
        assert!(near(best_mbps(&steps).unwrap(), 1_000.0));
        assert_eq!(best_mbps(&[]), None);
    }

    #[test]
    fn finds_the_median_of_an_odd_and_an_even_count() {
        assert_eq!(median(&[9.0, 1.0, 5.0]), Some(5.0));
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), Some(2.5));
        assert_eq!(median(&[]), None);
    }

    #[test]
    fn ignores_numbers_that_are_not_numbers_in_the_median() {
        assert_eq!(median(&[f64::NAN, 3.0, f64::INFINITY, 1.0]), Some(2.0));
    }

    #[test]
    fn accepts_an_ordinary_result() {
        assert!(validate(&test(94.2, 11.5, 14.0, Some("WAW"))).is_ok());
        assert!(validate(&test(0.0, 0.0, 0.0, None)).is_ok());
    }

    #[test]
    fn refuses_speeds_and_times_that_cannot_be_true() {
        for bad in [
            test(-1.0, 10.0, 10.0, None),
            test(100_001.0, 10.0, 10.0, None),
            test(10.0, f64::NAN, 10.0, None),
            test(10.0, 10.0, f64::INFINITY, None),
            test(10.0, 10.0, 60_001.0, None),
            test(10.0, 10.0, -0.5, None),
        ] {
            assert!(validate(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn refuses_a_server_place_that_is_not_a_short_code() {
        for server in ["", "TOOLONGCODE", "WA W", "W\u{c5}W", "<b>"] {
            assert!(
                validate(&test(10.0, 10.0, 10.0, Some(server))).is_err(),
                "{server:?}"
            );
        }
    }

    #[test]
    fn keeps_only_a_short_code_as_the_place() {
        assert_eq!(clean_place("WAW").as_deref(), Some("WAW"));
        assert_eq!(clean_place("Warsaw!"), None);
        assert_eq!(clean_place(""), None);
        assert_eq!(clean_place("NINECHARS"), None);
    }

    #[test]
    fn says_in_words_what_a_fast_link_is_good_for() {
        assert_eq!(
            summary(120.0, 20.0, 15.0),
            "Good for video in 4K on 4 screens at once."
        );
        assert_eq!(
            summary(12.0, 8.0, 15.0),
            "Good for video in HD on 2 screens at once."
        );
        assert_eq!(
            summary(26.0, 8.0, 15.0),
            "Good for video in 4K on one screen."
        );
    }

    #[test]
    fn says_so_when_the_link_is_slow() {
        assert_eq!(
            summary(2.0, 5.0, 20.0),
            "Slow. Web pages load, but video may stop and start."
        );
        assert_eq!(
            summary(4.0, 5.0, 20.0),
            "Enough for web pages and a video call. Video in HD may stop and start."
        );
    }

    #[test]
    fn adds_a_line_for_slow_sending_and_slow_reaction() {
        let text = summary(120.0, 1.0, 180.0);
        assert!(text.contains("Sending is slow"), "{text}");
        assert!(text.contains("slow to react"), "{text}");
        let fine = summary(120.0, 20.0, 15.0);
        assert!(!fine.contains("Sending is slow") && !fine.contains("slow to react"));
    }
}
