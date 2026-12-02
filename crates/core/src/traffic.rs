//! Speeds per program, worked out from byte counts (ADR-021).
//!
//! The Windows layer reports how many bytes each program moved since the last reading. A
//! speed over one reading would jump between "busy" and "nothing" for a program that sends in
//! bursts, so the speed is taken over the last few readings together.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use crate::api::ProgramTraffic;
use crate::net_source::ProgramBytes;

/// The speed covers about this long.
const WINDOW: Duration = Duration::from_secs(6);

/// The most programs listed. The rest moved very little.
const MOST_PROGRAMS: usize = 50;

/// One reading and how long it covers.
struct Sample {
    covers: Duration,
    programs: Vec<ProgramBytes>,
}

/// The last few readings.
#[derive(Default)]
pub struct TrafficWindow {
    samples: VecDeque<Sample>,
}

impl TrafficWindow {
    /// An empty window.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a reading that covers `covers` (the time since the reading before it).
    pub fn add(&mut self, covers: Duration, programs: Vec<ProgramBytes>) {
        if covers.is_zero() {
            return;
        }
        self.samples.push_back(Sample { covers, programs });
        // Keep the newest readings that fit in the window, and at least the newest one.
        while self.samples.len() > 1
            && self.total_time().saturating_sub(self.oldest_covers()) >= WINDOW
        {
            self.samples.pop_front();
        }
    }

    /// Forgets everything, for example when measuring stopped.
    pub fn clear(&mut self) {
        self.samples.clear();
    }

    /// Bytes per second for each program that moved data, busiest first. Programs with the same
    /// name (many processes of one browser) are added together.
    pub fn speeds(&self) -> Vec<ProgramTraffic> {
        let seconds = self.total_time().as_secs_f64();
        if seconds <= 0.0 {
            return Vec::new();
        }
        let mut totals: HashMap<String, (u64, u64)> = HashMap::new();
        for sample in &self.samples {
            for program in &sample.programs {
                let entry = totals.entry(program.process.display_name()).or_default();
                entry.0 = entry.0.saturating_add(program.received);
                entry.1 = entry.1.saturating_add(program.sent);
            }
        }
        let mut speeds: Vec<ProgramTraffic> = totals
            .into_iter()
            .map(|(program, (received, sent))| ProgramTraffic {
                program,
                download_bytes_per_sec: per_second(received, seconds),
                upload_bytes_per_sec: per_second(sent, seconds),
            })
            .filter(|speed| speed.download_bytes_per_sec + speed.upload_bytes_per_sec > 0)
            .collect();
        speeds.sort_by(|a, b| {
            let busy = |speed: &ProgramTraffic| {
                speed
                    .download_bytes_per_sec
                    .saturating_add(speed.upload_bytes_per_sec)
            };
            busy(b)
                .cmp(&busy(a))
                .then_with(|| a.program.to_lowercase().cmp(&b.program.to_lowercase()))
        });
        speeds.truncate(MOST_PROGRAMS);
        speeds
    }

    fn total_time(&self) -> Duration {
        self.samples.iter().map(|sample| sample.covers).sum()
    }

    fn oldest_covers(&self) -> Duration {
        self.samples
            .front()
            .map_or(Duration::ZERO, |sample| sample.covers)
    }
}

/// Bytes over `seconds`, rounded down. A speed that is not even one byte per second is zero.
fn per_second(bytes: u64, seconds: f64) -> u64 {
    // The value is non-negative and bounded by `bytes`, so the conversion cannot lose more than
    // the fraction that is rounded away on purpose.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a rounded speed in bytes per second needs no more precision than f64 gives"
    )]
    let speed = (bytes as f64 / seconds) as u64;
    speed
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use super::*;
    use crate::net_source::ProcessLabel;

    fn bytes(name: &str, pid: u32, sent: u64, received: u64) -> ProgramBytes {
        ProgramBytes {
            pid,
            process: ProcessLabel::Named(name.to_owned()),
            sent,
            received,
            remote: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        }
    }

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn divides_the_bytes_by_the_time_they_cover() {
        let mut window = TrafficWindow::new();
        window.add(secs(2), vec![bytes("chrome", 1, 1_000, 10_000)]);
        let speeds = window.speeds();
        assert_eq!(speeds.len(), 1);
        assert_eq!(speeds[0].program, "chrome");
        assert_eq!(speeds[0].download_bytes_per_sec, 5_000);
        assert_eq!(speeds[0].upload_bytes_per_sec, 500);
    }

    #[test]
    fn adds_processes_with_the_same_name() {
        let mut window = TrafficWindow::new();
        window.add(
            secs(1),
            vec![bytes("chrome", 1, 0, 300), bytes("chrome", 2, 0, 700)],
        );
        let speeds = window.speeds();
        assert_eq!(speeds.len(), 1);
        assert_eq!(speeds[0].download_bytes_per_sec, 1_000);
    }

    #[test]
    fn smooths_over_the_last_readings() {
        let mut window = TrafficWindow::new();
        window.add(secs(2), vec![bytes("steam", 1, 0, 6_000)]);
        window.add(secs(2), Vec::new());
        window.add(secs(2), Vec::new());
        // 6000 bytes over 6 seconds, not "nothing" for the last reading.
        assert_eq!(window.speeds()[0].download_bytes_per_sec, 1_000);
    }

    #[test]
    fn forgets_readings_that_are_too_old() {
        let mut window = TrafficWindow::new();
        window.add(secs(2), vec![bytes("old", 1, 0, 100_000)]);
        for _ in 0..3 {
            window.add(secs(2), Vec::new());
        }
        assert!(window.speeds().is_empty());
    }

    #[test]
    fn lists_the_busiest_program_first_and_leaves_out_idle_ones() {
        let mut window = TrafficWindow::new();
        window.add(
            secs(1),
            vec![
                bytes("quiet", 1, 10, 10),
                bytes("busy", 2, 5_000, 50_000),
                bytes("idle", 3, 0, 0),
            ],
        );
        let names: Vec<String> = window.speeds().into_iter().map(|s| s.program).collect();
        assert_eq!(names, ["busy", "quiet"]);
    }

    #[test]
    fn names_programs_the_way_connections_do() {
        let mut window = TrafficWindow::new();
        window.add(
            secs(1),
            vec![ProgramBytes {
                pid: 4,
                process: ProcessLabel::System,
                sent: 0,
                received: 100,
                remote: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            }],
        );
        assert_eq!(window.speeds()[0].program, "Windows system");
    }

    #[test]
    fn ignores_a_reading_that_covers_no_time_and_an_empty_window() {
        let mut window = TrafficWindow::new();
        assert!(window.speeds().is_empty());
        window.add(Duration::ZERO, vec![bytes("a", 1, 1, 1)]);
        assert!(window.speeds().is_empty());
    }

    #[test]
    fn clearing_forgets_everything() {
        let mut window = TrafficWindow::new();
        window.add(secs(1), vec![bytes("a", 1, 1_000, 1_000)]);
        window.clear();
        assert!(window.speeds().is_empty());
    }

    #[test]
    fn keeps_only_the_busiest_programs() {
        let mut window = TrafficWindow::new();
        let many = (0..80_u32)
            .map(|n| bytes(&format!("program{n:02}"), n, 0, 1_000 + u64::from(n)))
            .collect();
        window.add(secs(1), many);
        let speeds = window.speeds();
        assert_eq!(speeds.len(), MOST_PROGRAMS);
        assert_eq!(speeds[0].program, "program79");
    }
}
