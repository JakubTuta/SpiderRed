//! History must stay small, exact and quick to read after days and months of data (ADR-022).
//!
//! `keeps_three_days_small_and_exact` runs with the other tests. `keeps_a_year_within_the_size_cap`
//! simulates a year and takes a while, so it only runs on request:
//! `cargo test --release -p spiderred-store --test soak -- --ignored --nocapture`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers may panic on failure"
)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use spiderred_core::api::{HistoryRange, HistoryResolution};
use spiderred_core::devices::Sighting;
use spiderred_core::history::{HistoryBuffer, NameKind, PcUse, Scope, cutoffs, window};
use spiderred_core::model::{DeviceId, MacAddress};
use spiderred_store::Store;

/// The size cap of the real server (`HISTORY_MAX_BYTES`).
const CAP: u64 = 100 * 1024 * 1024;
const DAY_MS: u64 = 86_400_000;

/// How much there is to remember at every step.
struct Load {
    programs: usize,
    websites: usize,
    sites_per_program: usize,
    devices: usize,
    /// How many days the user keeps history.
    keep_days: u16,
}

/// A fake home that never sleeps, and what it should add up to.
struct Home<'a> {
    store: &'a Store,
    load: Load,
    buffer: HistoryBuffer,
    programs: Vec<String>,
    sites: Vec<String>,
    devices: Vec<DeviceId>,
    now: Timestamp,
    steps: u64,
    received: u64,
    sent: u64,
    watched_ms: u64,
    online_ms: Vec<u64>,
}

impl<'a> Home<'a> {
    fn new(store: &'a Store, load: Load, start: Timestamp) -> Self {
        let sightings: Vec<Sighting> = (0..load.devices)
            .map(|index| Sighting {
                mac: MacAddress::new([
                    0xda,
                    0xa1,
                    0x19,
                    0,
                    u8::try_from(index / 256).unwrap(),
                    u8::try_from(index % 256).unwrap(),
                ]),
                ips: vec![],
                confirmed: true,
                is_this_pc: false,
            })
            .collect();
        store.record_sightings(&sightings, start).unwrap();
        let devices = store
            .list_devices()
            .unwrap()
            .into_iter()
            .map(|device| device.id)
            .collect::<Vec<_>>();
        assert_eq!(devices.len(), load.devices);
        Self {
            store,
            buffer: HistoryBuffer::new(),
            programs: (0..load.programs)
                .map(|n| format!("program-{n}.exe"))
                .collect(),
            sites: (0..load.websites)
                .map(|n| format!("site-{n}.example.com"))
                .collect(),
            online_ms: vec![0; devices.len()],
            devices,
            load,
            now: start,
            steps: 0,
            received: 0,
            sent: 0,
            watched_ms: 0,
        }
    }

    /// Lives `length` of home life, one reading every `step`, saving after each and cleaning up
    /// once an hour, as the server does.
    fn live(&mut self, length: Duration, step: Duration) {
        let mut since_cleanup = Duration::ZERO;
        for _ in 0..length.as_secs() / step.as_secs() {
            self.now = self.now.checked_add(step).unwrap();
            self.steps += 1;
            self.measure(step);
            let batch = self.buffer.drain(&TimeZone::UTC);
            self.store.record_history(&batch).unwrap();
            since_cleanup += step;
            if since_cleanup >= Duration::from_hours(1) {
                self.clean_up();
                since_cleanup = Duration::ZERO;
            }
        }
        self.clean_up();
    }

    fn clean_up(&self) {
        self.store
            .prune_history(&cutoffs(self.now, self.load.keep_days, &TimeZone::UTC))
            .unwrap();
        self.store.trim_history(CAP).unwrap();
    }

    fn measure(&mut self, step: Duration) {
        let step_ms = u64::try_from(step.as_millis()).unwrap();
        self.buffer.add_watch(self.now, step);
        self.watched_ms += step_ms;

        // Every device is away for a third of the time, each at its own hours.
        let mut online = Vec::new();
        for (index, id) in self.devices.iter().enumerate() {
            if !(self.steps + u64::try_from(index).unwrap()).is_multiple_of(3) {
                online.push(*id);
                self.online_ms[index] += step_ms;
            }
        }
        self.buffer.add_presence(self.now, step, &online);

        let mut uses = Vec::new();
        let (mut received, mut sent) = (0, 0);
        let step_no = usize::try_from(self.steps).unwrap();
        for (program_index, program) in self.programs.iter().enumerate() {
            for k in 0..self.load.sites_per_program {
                let site = (step_no * 7 + program_index * 13 + k) % self.sites.len();
                let down = 1_000 + (self.steps % 13) * 100 + u64::try_from(program_index).unwrap();
                let up = 100 + u64::try_from(k).unwrap();
                received += down;
                sent += up;
                uses.push(PcUse {
                    program,
                    website: self.sites.get(site).map(String::as_str),
                    internet: true,
                    received: down,
                    sent: up,
                });
            }
        }
        self.buffer.add_pc(self.now, step, &uses);
        self.buffer
            .add_home(self.now, step, received + 500, sent + 50);
        self.received += received;
        self.sent += sent;
    }
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn sum(store: &Store, resolution: HistoryResolution, scope: Scope) -> (u64, u64, u64) {
    store
        .usage_rows(resolution, 0, i64::MAX)
        .unwrap()
        .iter()
        .filter(|row| row.scope == scope)
        .fold((0, 0, 0), |(received, sent, measured), row| {
            (
                received + row.totals.received,
                sent + row.totals.sent,
                measured + row.totals.measured_ms,
            )
        })
}

#[test]
fn keeps_three_days_small_and_exact() {
    let store = Store::open_in_memory().unwrap();
    let load = Load {
        programs: 5,
        websites: 40,
        sites_per_program: 2,
        devices: 4,
        keep_days: 30,
    };
    let mut home = Home::new(&store, load, at("2026-12-01T00:00:00Z"));
    home.live(Duration::from_hours(72), Duration::from_mins(1));

    // Minute rows are only kept for two days; the rest is kept as hours and days.
    let rows = |resolution| store.usage_rows(resolution, 0, i64::MAX).unwrap().len();
    assert!(
        rows(HistoryResolution::Minute) <= 4 * (48 * 60 + 1),
        "minute rows: {}",
        rows(HistoryResolution::Minute)
    );
    assert!(
        rows(HistoryResolution::Minute) >= 4 * 47 * 60,
        "two days of minutes stay: {}",
        rows(HistoryResolution::Minute)
    );
    // The last reading lands exactly on midnight, so it starts one more hour and one more day.
    assert!((4 * 72..=4 * 73).contains(&rows(HistoryResolution::Hour)));
    assert!((4 * 3..=4 * 4).contains(&rows(HistoryResolution::Day)));
    assert!(store.used_bytes().unwrap() < 20 * 1024 * 1024);

    // Nothing was lost or counted twice on the way, at any size of bucket.
    for resolution in [HistoryResolution::Hour, HistoryResolution::Day] {
        assert_eq!(
            sum(&store, resolution, Scope::Pc),
            (home.received, home.sent, home.watched_ms),
            "{resolution:?}"
        );
        assert_eq!(sum(&store, resolution, Scope::Watch).2, home.watched_ms);
    }
    assert_eq!(home.watched_ms, 3 * DAY_MS);

    let programs = store
        .top_names(NameKind::Program, HistoryResolution::Day, 0, i64::MAX, 10)
        .unwrap();
    assert_eq!(programs.len(), 5);
    assert_eq!(
        programs
            .iter()
            .map(|usage| usage.received_bytes)
            .sum::<u64>(),
        home.received
    );
    assert!(
        programs
            .windows(2)
            .all(|pair| pair[0].received_bytes + pair[0].sent_bytes
                >= pair[1].received_bytes + pair[1].sent_bytes),
        "busiest first"
    );
    let websites = store
        .top_names(NameKind::Website, HistoryResolution::Day, 0, i64::MAX, 100)
        .unwrap();
    assert_eq!(
        websites
            .iter()
            .map(|usage| usage.received_bytes)
            .sum::<u64>(),
        home.received
    );

    let mut online: HashMap<i64, u64> = HashMap::new();
    for row in store
        .presence_rows(HistoryResolution::Day, 0, i64::MAX)
        .unwrap()
    {
        *online.entry(row.device_id.0).or_default() += row.online_ms;
    }
    for (index, id) in home.devices.iter().enumerate() {
        assert_eq!(
            online.get(&id.0),
            home.online_ms.get(index),
            "device {index}"
        );
    }
}

/// A scratch folder removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("spiderred-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "simulates a year and takes a few minutes; run it by hand in release mode"]
fn keeps_a_year_within_the_size_cap() {
    let dir = TempDir::new("soak");
    let path = dir.0.join("spiderred.db");
    let store = Store::open(&path).unwrap();
    // A busy home: 30 programs, 3 000 websites over the year, 20 devices.
    let load = Load {
        programs: 30,
        websites: 3_000,
        sites_per_program: 5,
        devices: 20,
        keep_days: 365,
    };
    let started = Instant::now();
    let mut home = Home::new(&store, load, at("2025-12-02T00:00:00Z"));
    // Old days in coarse steps, to finish in a few minutes. The last two days run minute by
    // minute, because those are the days that keep a row for every minute.
    home.live(Duration::from_hours(363 * 24), Duration::from_mins(30));
    home.live(Duration::from_hours(2 * 24), Duration::from_mins(1));
    eprintln!("simulated a year in {:.1?}", started.elapsed());

    let used = store.used_bytes().unwrap();
    let file = std::fs::metadata(&path).unwrap().len();
    eprintln!(
        "database in use: {} MB, file: {} MB, cap: {} MB",
        used / 1_000_000,
        file / 1_000_000,
        CAP / 1_000_000
    );
    assert!(used <= CAP, "used {used} bytes, cap {CAP}");
    for resolution in [
        HistoryResolution::Minute,
        HistoryResolution::Hour,
        HistoryResolution::Day,
    ] {
        eprintln!(
            "{resolution:?} usage rows: {}",
            store.usage_rows(resolution, 0, i64::MAX).unwrap().len()
        );
    }
    assert_eq!(
        sum(&store, HistoryResolution::Day, Scope::Watch).2,
        home.watched_ms,
        "a year of watching, none lost"
    );

    // Every view the History page asks for must be quick.
    let zone = TimeZone::UTC;
    for range in [
        HistoryRange::Hour,
        HistoryRange::Day,
        HistoryRange::Week,
        HistoryRange::Month,
        HistoryRange::Year,
    ] {
        let starts = window(range, home.now, &zone);
        let (from, to) = (
            starts.first().unwrap().as_millisecond(),
            starts.last().unwrap().as_millisecond(),
        );
        let resolution = range.resolution();
        let began = Instant::now();
        store.usage_rows(resolution, from, to).unwrap();
        store
            .top_names(NameKind::Program, resolution, from, to, 10)
            .unwrap();
        store
            .top_names(NameKind::Website, resolution, from, to, 10)
            .unwrap();
        store.presence_rows(resolution, from, to).unwrap();
        let took = began.elapsed();
        eprintln!("{range:?}: all four views in {took:.1?}");
        assert!(took < Duration::from_secs(2), "{range:?} took {took:?}");
    }
}
