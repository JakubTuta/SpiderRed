//! History of network use and of who was online (ADR-022).
//!
//! The monitor adds measurements to a [`HistoryBuffer`] each minute; about once a minute it is
//! drained into a [`HistoryBatch`]: the same numbers as minute, hour and day rows, which the
//! store adds to what it holds. Nothing here reads the clock or the disk. Hours and days follow
//! the PC's time zone. Every row says how long it was measured, because "not measured" and
//! "nothing used" are different.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use jiff::tz::TimeZone;
use jiff::{RoundMode, Span, Timestamp, Unit, ZonedRound};

use crate::api::{BlockedBucket, HistoryRange, HistoryResolution, UsageBucket};
use crate::model::DeviceId;
use crate::program_files::ProgramFileRow;

const MINUTE_MS: i64 = 60_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
const DAY_MS: i64 = 24 * HOUR_MS;

/// The buffer holds at most this many minutes. When the database cannot be written for longer,
/// the oldest minutes are dropped.
pub(crate) const MAX_BUFFERED_MINUTES: usize = 60;

/// The most programs kept per minute. Anything beyond it only counts in the totals.
pub(crate) const MAX_PROGRAMS_PER_MINUTE: usize = 100;

/// The most websites kept per minute. Anything beyond it only counts in the totals.
pub(crate) const MAX_WEBSITES_PER_MINUTE: usize = 200;

/// The most pairs of device and name kept per minute. Anything beyond it only counts in the
/// sensor's total.
pub(crate) const MAX_LOOKUP_PAIRS_PER_MINUTE: usize = 500;

/// Minute rows are kept this long.
pub(crate) const KEEP_MINUTES_FOR: Duration = Duration::from_hours(48);

/// Hour rows are kept this many days, or as long as the history is kept if that is shorter.
pub(crate) const KEEP_HOURS_FOR_DAYS: u16 = 31;

/// Where a byte count or a measuring time belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Scope {
    /// SpiderRed itself was running. Carries no bytes, only time.
    Watch,
    /// Everything this PC sent and received.
    Pc,
    /// The part of this PC's traffic that went to addresses on the internet.
    Internet,
    /// The whole home, from the router's counters.
    Home,
}

impl Scope {
    /// The name used in the database.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Watch => "watch",
            Self::Pc => "pc",
            Self::Internet => "internet",
            Self::Home => "home",
        }
    }

    /// The scope a database name stands for.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "watch" => Some(Self::Watch),
            "pc" => Some(Self::Pc),
            "internet" => Some(Self::Internet),
            "home" => Some(Self::Home),
            _ => None,
        }
    }

    const ALL: [Self; 4] = [Self::Watch, Self::Pc, Self::Internet, Self::Home];

    const fn index(self) -> usize {
        match self {
            Self::Watch => 0,
            Self::Pc => 1,
            Self::Internet => 2,
            Self::Home => 3,
        }
    }
}

/// What a name in the history stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NameKind {
    /// A program on this PC.
    Program,
    /// A website, by the name a program looked up (ADR-021, ADR-023).
    Website,
}

impl NameKind {
    /// The name used in the database.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Program => "program",
            Self::Website => "website",
        }
    }
}

/// Bytes and measuring time of one scope in one bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Totals {
    /// Bytes received.
    pub received: u64,
    /// Bytes sent.
    pub sent: u64,
    /// How long it was measured, in milliseconds.
    pub measured_ms: u64,
}

impl Totals {
    fn is_empty(&self) -> bool {
        self.received == 0 && self.sent == 0 && self.measured_ms == 0
    }

    fn add(&mut self, other: Self) {
        self.received = self.received.saturating_add(other.received);
        self.sent = self.sent.saturating_add(other.sent);
        self.measured_ms = self.measured_ms.saturating_add(other.measured_ms);
    }
}

/// One row of `usage_history`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsageRow {
    /// How long the bucket is.
    pub resolution: HistoryResolution,
    /// When the bucket starts, in Unix milliseconds.
    pub bucket_ms: i64,
    /// What the numbers are about.
    pub scope: Scope,
    /// The numbers.
    pub totals: Totals,
}

/// One row of `name_history`: what one program or website used in one bucket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameRow {
    /// How long the bucket is.
    pub resolution: HistoryResolution,
    /// When the bucket starts, in Unix milliseconds.
    pub bucket_ms: i64,
    /// Program or website.
    pub kind: NameKind,
    /// The name.
    pub name: String,
    /// Bytes received.
    pub received: u64,
    /// Bytes sent.
    pub sent: u64,
}

/// One row of `presence_history`: how long a device was online in one bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PresenceRow {
    /// How long the bucket is.
    pub resolution: HistoryResolution,
    /// When the bucket starts, in Unix milliseconds.
    pub bucket_ms: i64,
    /// The device.
    pub device_id: DeviceId,
    /// How long it was online, in milliseconds.
    pub online_ms: u64,
}

/// One row of `lookup_history`: how often a device asked for a name in one bucket (ADR-027).
/// There are hour and day rows only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookupRow {
    /// How long the bucket is.
    pub resolution: HistoryResolution,
    /// When the bucket starts, in Unix milliseconds.
    pub bucket_ms: i64,
    /// The device that asked.
    pub device_id: DeviceId,
    /// The name it asked for.
    pub name: String,
    /// How many times.
    pub lookups: u64,
    /// How many of them a rule or a block list answered with "no".
    pub blocked: u64,
}

/// One row of `sensor_history`: how long the DNS sensor listened in one bucket, and how many
/// lookups it saw from all devices together, also the ones that are not listed by device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SensorRow {
    /// How long the bucket is.
    pub resolution: HistoryResolution,
    /// When the bucket starts, in Unix milliseconds.
    pub bucket_ms: i64,
    /// How long the sensor listened, in milliseconds.
    pub measured_ms: u64,
    /// How many lookups it saw.
    pub lookups: u64,
    /// How many of them a rule or a block list answered with "no".
    pub blocked: u64,
}

/// Everything one flush writes. The rows are to be added to what the database holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryBatch {
    /// Numbers per scope.
    pub usage: Vec<UsageRow>,
    /// Numbers per program and website.
    pub names: Vec<NameRow>,
    /// Time online per device.
    pub presence: Vec<PresenceRow>,
    /// Name lookups per device and name.
    pub lookups: Vec<LookupRow>,
    /// How long the DNS sensor listened, and how many lookups it saw.
    pub sensor: Vec<SensorRow>,
    /// What the files of the programs in `names` say about themselves (ADR-025). The server
    /// fills this in after the batch is drained.
    pub program_files: Vec<ProgramFileRow>,
}

impl HistoryBatch {
    /// There is nothing to write.
    pub fn is_empty(&self) -> bool {
        self.usage.is_empty()
            && self.names.is_empty()
            && self.presence.is_empty()
            && self.lookups.is_empty()
            && self.sensor.is_empty()
            && self.program_files.is_empty()
    }
}

/// What one program moved, and to whom, since the last reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcUse<'a> {
    /// Program name to show.
    pub program: &'a str,
    /// The website the other side is known by, if a lookup said so.
    pub website: Option<&'a str>,
    /// The other side is an address on the internet.
    pub internet: bool,
    /// Bytes received.
    pub received: u64,
    /// Bytes sent.
    pub sent: u64,
}

/// How often one device asked for one name, as the DNS sensor counted it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceLookup<'a> {
    /// The device that asked.
    pub device: DeviceId,
    /// The name it asked for.
    pub name: &'a str,
    /// How many times.
    pub count: u32,
    /// How many of them a rule or a block list answered with "no".
    pub blocked: u32,
}

#[derive(Default)]
struct Minute {
    totals: [Totals; 4],
    programs: HashMap<String, (u64, u64)>,
    websites: HashMap<String, (u64, u64)>,
    online_ms: HashMap<DeviceId, u64>,
    /// How often a device asked for a name, and how often of that it was blocked.
    lookups: HashMap<(DeviceId, String), (u64, u64)>,
    sensor_ms: u64,
    sensor_lookups: u64,
    sensor_blocked: u64,
}

/// What was measured since the last flush, kept per minute. Memory only.
#[derive(Default)]
pub struct HistoryBuffer {
    minutes: BTreeMap<i64, Minute>,
}

impl HistoryBuffer {
    /// An empty buffer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Nothing has been added since the last flush.
    pub fn is_empty(&self) -> bool {
        self.minutes.is_empty()
    }

    /// SpiderRed was running for `elapsed` up to `at`.
    pub fn add_watch(&mut self, at: Timestamp, elapsed: Duration) {
        let minute = self.minute(at);
        minute.totals[Scope::Watch.index()].measured_ms += millis(elapsed);
        self.trim();
    }

    /// The devices in `online` were online for `elapsed` up to `at`.
    pub fn add_presence(&mut self, at: Timestamp, elapsed: Duration, online: &[DeviceId]) {
        let ms = millis(elapsed);
        let minute = self.minute(at);
        for device in online {
            let entry = minute.online_ms.entry(*device).or_default();
            *entry = entry.saturating_add(ms);
        }
        self.trim();
    }

    /// The device was online from `from` to `to`. The time goes into the minutes it belongs to,
    /// so a long stretch does not fill one minute beyond its length.
    pub fn add_online_span(&mut self, device: DeviceId, from: Timestamp, to: Timestamp) {
        let end = to.as_millisecond();
        let mut start = from.as_millisecond();
        while start < end {
            let minute_start = start - start.rem_euclid(MINUTE_MS);
            let stop = end.min(minute_start + MINUTE_MS);
            let minute = self.minutes.entry(minute_start).or_default();
            let entry = minute.online_ms.entry(device).or_default();
            *entry = entry.saturating_add(u64::try_from(stop - start).unwrap_or(0));
            start = stop;
        }
        self.trim();
    }

    /// This PC's traffic was measured for `elapsed` up to `at`, and these programs moved data.
    pub fn add_pc(&mut self, at: Timestamp, elapsed: Duration, uses: &[PcUse<'_>]) {
        let ms = millis(elapsed);
        let minute = self.minute(at);
        minute.totals[Scope::Pc.index()].measured_ms += ms;
        minute.totals[Scope::Internet.index()].measured_ms += ms;
        for usage in uses {
            let bytes = Totals {
                received: usage.received,
                sent: usage.sent,
                measured_ms: 0,
            };
            minute.totals[Scope::Pc.index()].add(bytes);
            if usage.internet {
                minute.totals[Scope::Internet.index()].add(bytes);
            }
            if usage.received == 0 && usage.sent == 0 {
                continue;
            }
            add_name(
                &mut minute.programs,
                usage.program,
                usage,
                MAX_PROGRAMS_PER_MINUTE,
            );
            if let Some(website) = usage.website {
                add_name(
                    &mut minute.websites,
                    website,
                    usage,
                    MAX_WEBSITES_PER_MINUTE,
                );
            }
        }
        self.trim();
    }

    /// The DNS sensor listened for `listened` up to `at` and saw `total` lookups, `blocked` of
    /// them answered with "no", and `named` of them by device and name. Nothing is added when it
    /// did neither.
    pub fn add_lookups(
        &mut self,
        at: Timestamp,
        listened: Duration,
        total: u64,
        blocked: u64,
        named: &[DeviceLookup<'_>],
    ) {
        let ms = millis(listened);
        if ms == 0 && total == 0 {
            return;
        }
        let minute = self.minute(at);
        minute.sensor_ms = minute.sensor_ms.saturating_add(ms);
        minute.sensor_lookups = minute.sensor_lookups.saturating_add(total);
        minute.sensor_blocked = minute.sensor_blocked.saturating_add(blocked);
        for lookup in named {
            let key = (lookup.device, lookup.name.to_owned());
            let more = (u64::from(lookup.count), u64::from(lookup.blocked));
            if let Some(count) = minute.lookups.get_mut(&key) {
                count.0 = count.0.saturating_add(more.0);
                count.1 = count.1.saturating_add(more.1);
            } else if minute.lookups.len() < MAX_LOOKUP_PAIRS_PER_MINUTE {
                minute.lookups.insert(key, more);
            }
        }
        self.trim();
    }

    /// The router's counters moved by these bytes over `elapsed` up to `at`.
    pub fn add_home(&mut self, at: Timestamp, elapsed: Duration, received: u64, sent: u64) {
        let minute = self.minute(at);
        minute.totals[Scope::Home.index()].add(Totals {
            received,
            sent,
            measured_ms: millis(elapsed),
        });
        self.trim();
    }

    /// Takes everything out, as rows for each resolution. The buffer is empty afterwards.
    pub fn drain(&mut self, zone: &TimeZone) -> HistoryBatch {
        let minutes = std::mem::take(&mut self.minutes);
        let mut sums = Sums::default();
        for (minute_ms, minute) in minutes {
            let at = from_ms(minute_ms);
            for (rank, resolution) in RESOLUTIONS.into_iter().enumerate() {
                let bucket = bucket_start(resolution, at, zone).as_millisecond();
                sums.add(rank, bucket, &minute);
            }
        }
        sums.into_batch()
    }

    fn minute(&mut self, at: Timestamp) -> &mut Minute {
        let ms = at.as_millisecond();
        self.minutes
            .entry(ms - ms.rem_euclid(MINUTE_MS))
            .or_default()
    }

    /// Drops the oldest minutes when the database could not be written for a long time.
    fn trim(&mut self) {
        while self.minutes.len() > MAX_BUFFERED_MINUTES {
            self.minutes.pop_first();
        }
    }
}

/// The resolutions rows are written at, in the order of their `rank`.
const RESOLUTIONS: [HistoryResolution; 3] = [
    HistoryResolution::Minute,
    HistoryResolution::Hour,
    HistoryResolution::Day,
];

/// The minutes of a drain, added up into buckets. The first number of a key is the rank of the
/// resolution in [`RESOLUTIONS`], the second the start of the bucket.
#[derive(Default)]
struct Sums {
    usage: HashMap<(usize, i64, Scope), Totals>,
    names: HashMap<(usize, i64, NameKind, String), (u64, u64)>,
    presence: HashMap<(usize, i64, DeviceId), u64>,
    lookups: HashMap<(usize, i64, DeviceId, String), (u64, u64)>,
    sensor: HashMap<(usize, i64), (u64, u64, u64)>,
}

impl Sums {
    /// Adds one minute to the bucket of resolution `rank` that starts at `bucket`.
    fn add(&mut self, rank: usize, bucket: i64, minute: &Minute) {
        for scope in Scope::ALL {
            let totals = minute.totals[scope.index()];
            if !totals.is_empty() {
                self.usage
                    .entry((rank, bucket, scope))
                    .or_default()
                    .add(totals);
            }
        }
        for (kind, map) in [
            (NameKind::Program, &minute.programs),
            (NameKind::Website, &minute.websites),
        ] {
            for (name, (received, sent)) in map {
                let entry = self
                    .names
                    .entry((rank, bucket, kind, name.clone()))
                    .or_default();
                entry.0 = entry.0.saturating_add(*received);
                entry.1 = entry.1.saturating_add(*sent);
            }
        }
        for (device, online_ms) in &minute.online_ms {
            let entry = self.presence.entry((rank, bucket, *device)).or_default();
            *entry = entry.saturating_add(*online_ms);
        }
        if minute.sensor_ms > 0 || minute.sensor_lookups > 0 {
            let entry = self.sensor.entry((rank, bucket)).or_default();
            entry.0 = entry.0.saturating_add(minute.sensor_ms);
            entry.1 = entry.1.saturating_add(minute.sensor_lookups);
            entry.2 = entry.2.saturating_add(minute.sensor_blocked);
        }
        // Names per device are kept by the hour and the day only.
        if RESOLUTIONS.get(rank) != Some(&HistoryResolution::Minute) {
            for ((device, name), (count, blocked)) in &minute.lookups {
                let entry = self
                    .lookups
                    .entry((rank, bucket, *device, name.clone()))
                    .or_default();
                entry.0 = entry.0.saturating_add(*count);
                entry.1 = entry.1.saturating_add(*blocked);
            }
        }
    }

    /// The rows, in a fixed order that keeps tests and database writes predictable.
    fn into_batch(self) -> HistoryBatch {
        let resolution = |rank: usize| {
            RESOLUTIONS
                .get(rank)
                .copied()
                .unwrap_or(HistoryResolution::Day)
        };
        let mut batch = HistoryBatch {
            usage: self
                .usage
                .into_iter()
                .map(|((rank, bucket_ms, scope), totals)| UsageRow {
                    resolution: resolution(rank),
                    bucket_ms,
                    scope,
                    totals,
                })
                .collect(),
            names: self
                .names
                .into_iter()
                .map(
                    |((rank, bucket_ms, kind, name), (received, sent))| NameRow {
                        resolution: resolution(rank),
                        bucket_ms,
                        kind,
                        name,
                        received,
                        sent,
                    },
                )
                .collect(),
            presence: self
                .presence
                .into_iter()
                .map(|((rank, bucket_ms, device_id), online_ms)| PresenceRow {
                    resolution: resolution(rank),
                    bucket_ms,
                    device_id,
                    online_ms,
                })
                .collect(),
            lookups: self
                .lookups
                .into_iter()
                .map(
                    |((rank, bucket_ms, device_id, name), (lookups, blocked))| LookupRow {
                        resolution: resolution(rank),
                        bucket_ms,
                        device_id,
                        name,
                        lookups,
                        blocked,
                    },
                )
                .collect(),
            sensor: self
                .sensor
                .into_iter()
                .map(
                    |((rank, bucket_ms), (measured_ms, lookups, blocked))| SensorRow {
                        resolution: resolution(rank),
                        bucket_ms,
                        measured_ms,
                        lookups,
                        blocked,
                    },
                )
                .collect(),
            program_files: Vec::new(),
        };
        batch
            .usage
            .sort_by_key(|row| (rank_of(row.resolution), row.bucket_ms, row.scope));
        batch.names.sort_by(|a, b| {
            (rank_of(a.resolution), a.bucket_ms, a.kind, &a.name).cmp(&(
                rank_of(b.resolution),
                b.bucket_ms,
                b.kind,
                &b.name,
            ))
        });
        batch
            .presence
            .sort_by_key(|row| (rank_of(row.resolution), row.bucket_ms, row.device_id));
        batch.lookups.sort_by(|a, b| {
            (rank_of(a.resolution), a.bucket_ms, a.device_id, &a.name).cmp(&(
                rank_of(b.resolution),
                b.bucket_ms,
                b.device_id,
                &b.name,
            ))
        });
        batch
            .sensor
            .sort_by_key(|row| (rank_of(row.resolution), row.bucket_ms));
        batch
    }
}

fn rank_of(resolution: HistoryResolution) -> u8 {
    match resolution {
        HistoryResolution::Minute => 0,
        HistoryResolution::Hour => 1,
        HistoryResolution::Day => 2,
    }
}

fn add_name(map: &mut HashMap<String, (u64, u64)>, name: &str, usage: &PcUse<'_>, most: usize) {
    if let Some(entry) = map.get_mut(name) {
        entry.0 = entry.0.saturating_add(usage.received);
        entry.1 = entry.1.saturating_add(usage.sent);
    } else if map.len() < most {
        map.insert(name.to_owned(), (usage.received, usage.sent));
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn from_ms(ms: i64) -> Timestamp {
    Timestamp::from_millisecond(ms).unwrap_or(Timestamp::UNIX_EPOCH)
}

/// When the bucket that holds `at` starts. Minutes start on the minute. Hours and days start on
/// the hour and at midnight of `zone`.
pub fn bucket_start(resolution: HistoryResolution, at: Timestamp, zone: &TimeZone) -> Timestamp {
    let floor_utc = |unit_ms: i64| {
        let ms = at.as_millisecond();
        from_ms(ms - ms.rem_euclid(unit_ms))
    };
    match resolution {
        HistoryResolution::Minute => floor_utc(MINUTE_MS),
        HistoryResolution::Hour => at
            .to_zoned(zone.clone())
            .round(
                ZonedRound::new()
                    .smallest(Unit::Hour)
                    .mode(RoundMode::Floor),
            )
            .map_or_else(|_| floor_utc(HOUR_MS), |local| local.timestamp()),
        HistoryResolution::Day => at
            .to_zoned(zone.clone())
            .start_of_day()
            .map_or_else(|_| floor_utc(DAY_MS), |local| local.timestamp()),
    }
}

/// When each bucket of `range` starts, oldest first. The last one is the bucket that holds
/// `now`. Buckets never overlap, also across a change to or from summer time.
pub fn window(range: HistoryRange, now: Timestamp, zone: &TimeZone) -> Vec<Timestamp> {
    let resolution = range.resolution();
    let mut current = bucket_start(resolution, now, zone);
    let mut starts = vec![current];
    for _ in 1..range.buckets() {
        let before = from_ms(current.as_millisecond() - 1);
        current = bucket_start(resolution, before, zone);
        starts.push(current);
    }
    starts.reverse();
    starts
}

/// Where rows older than these times are deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cutoffs {
    /// Minute rows that start before this are deleted (Unix milliseconds).
    pub minute_before_ms: i64,
    /// Hour rows that start before this are deleted.
    pub hour_before_ms: i64,
    /// Day rows that start before this are deleted.
    pub day_before_ms: i64,
}

/// What to delete at `now` when history is kept for `days`: that many whole days of `zone` plus
/// today (ADR-026). Hour and day rows are cut at midnight, so a week of history is always seven
/// full days and the report card can compare whole weeks.
pub fn cutoffs(now: Timestamp, days: u16, zone: &TimeZone) -> Cutoffs {
    let now_ms = now.as_millisecond();
    let today = bucket_start(HistoryResolution::Day, now, zone);
    Cutoffs {
        minute_before_ms: now_ms
            .saturating_sub(i64::try_from(millis(KEEP_MINUTES_FOR)).unwrap_or(0)),
        hour_before_ms: days_before(today, days.min(KEEP_HOURS_FOR_DAYS), zone).as_millisecond(),
        day_before_ms: days_before(today, days, zone).as_millisecond(),
    }
}

/// The start of the local day that is `count` days before the day starting at `day_start`.
/// Counts calendar days, so it is right across a change to or from summer time.
pub(crate) fn days_before(day_start: Timestamp, count: u16, zone: &TimeZone) -> Timestamp {
    day_start
        .to_zoned(zone.clone())
        .checked_sub(Span::new().days(i64::from(count)))
        .and_then(|day| day.start_of_day())
        .map_or_else(
            |_| from_ms(day_start.as_millisecond() - i64::from(count) * DAY_MS),
            |day| day.timestamp(),
        )
}

/// When the week that holds `at` starts: Monday at midnight of `zone`.
pub fn week_start(at: Timestamp, zone: &TimeZone) -> Timestamp {
    let local = at.to_zoned(zone.clone());
    let since_monday = i64::from(local.weekday().to_monday_zero_offset());
    days_before(
        bucket_start(HistoryResolution::Day, at, zone),
        u16::try_from(since_monday).unwrap_or(0),
        zone,
    )
}

/// One [`BlockedBucket`] for each start in `starts`, filled from the rows of the name server
/// sensor. A start with no row has zeros everywhere, including the measuring time.
pub fn blocked_buckets(starts: &[Timestamp], rows: &[SensorRow]) -> Vec<BlockedBucket> {
    let by_start: HashMap<i64, &SensorRow> = rows.iter().map(|row| (row.bucket_ms, row)).collect();
    starts
        .iter()
        .map(|start| {
            let row = by_start.get(&start.as_millisecond());
            BlockedBucket {
                start: *start,
                blocked: row.map_or(0, |row| row.blocked),
                lookups: row.map_or(0, |row| row.lookups),
                measured_seconds: row.map_or(0, |row| seconds(row.measured_ms)),
            }
        })
        .collect()
}

/// One [`UsageBucket`] for each start in `starts`, filled from `rows`. A start with no row has
/// zeros everywhere, including the measuring time.
pub fn usage_buckets(starts: &[Timestamp], rows: &[UsageRow]) -> Vec<UsageBucket> {
    let index: HashMap<i64, usize> = starts
        .iter()
        .enumerate()
        .map(|(position, start)| (start.as_millisecond(), position))
        .collect();
    let mut totals: Vec<[Totals; 4]> = vec![[Totals::default(); 4]; starts.len()];
    for row in rows {
        if let Some(position) = index.get(&row.bucket_ms)
            && let Some(slot) = totals.get_mut(*position)
        {
            slot[row.scope.index()].add(row.totals);
        }
    }
    starts
        .iter()
        .zip(totals)
        .map(|(start, scopes)| {
            let pc = scopes[Scope::Pc.index()];
            let home = scopes[Scope::Home.index()];
            UsageBucket {
                start: *start,
                watched_seconds: seconds(scopes[Scope::Watch.index()].measured_ms),
                this_pc_received_bytes: pc.received,
                this_pc_sent_bytes: pc.sent,
                this_pc_measured_seconds: seconds(pc.measured_ms),
                home_received_bytes: home.received,
                home_sent_bytes: home.sent,
                home_measured_seconds: seconds(home.measured_ms),
            }
        })
        .collect()
}

/// Seconds online per device and bucket, for the devices in `rows`. Each list has one number for
/// each start in `starts`.
pub fn presence_by_device(
    starts: &[Timestamp],
    rows: &[PresenceRow],
) -> BTreeMap<DeviceId, Vec<u32>> {
    let index: HashMap<i64, usize> = starts
        .iter()
        .enumerate()
        .map(|(position, start)| (start.as_millisecond(), position))
        .collect();
    let mut milliseconds: BTreeMap<DeviceId, Vec<u64>> = BTreeMap::new();
    for row in rows {
        let Some(position) = index.get(&row.bucket_ms) else {
            continue;
        };
        let cells = milliseconds
            .entry(row.device_id)
            .or_insert_with(|| vec![0; starts.len()]);
        if let Some(cell) = cells.get_mut(*position) {
            *cell = cell.saturating_add(row.online_ms);
        }
    }
    milliseconds
        .into_iter()
        .map(|(device, cells)| (device, cells.into_iter().map(seconds).collect()))
        .collect()
}

/// Whole seconds, rounded to the nearest.
fn seconds(ms: u64) -> u32 {
    u32::try_from(ms.saturating_add(500) / 1000).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn utc() -> TimeZone {
        TimeZone::UTC
    }

    /// Central Europe: UTC+1, UTC+2 in summer. Summer time began on 2026-03-29.
    fn berlin() -> TimeZone {
        TimeZone::posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap()
    }

    fn pc_use<'a>(
        program: &'a str,
        website: Option<&'a str>,
        internet: bool,
        received: u64,
    ) -> PcUse<'a> {
        PcUse {
            program,
            website,
            internet,
            received,
            sent: received / 10,
        }
    }

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn buckets_start_on_the_minute_the_hour_and_midnight() {
        let now = at("2026-12-02T10:34:56.789Z");
        assert_eq!(
            bucket_start(HistoryResolution::Minute, now, &utc()),
            at("2026-12-02T10:34:00Z")
        );
        assert_eq!(
            bucket_start(HistoryResolution::Hour, now, &utc()),
            at("2026-12-02T10:00:00Z")
        );
        assert_eq!(
            bucket_start(HistoryResolution::Day, now, &utc()),
            at("2026-12-02T00:00:00Z")
        );
    }

    #[test]
    fn hours_and_days_follow_the_local_clock() {
        let india = TimeZone::fixed(jiff::tz::Offset::from_seconds(19_800).unwrap());
        // 12:20 UTC is 17:50 in India, so the hour started at 17:00 there: 11:30 UTC.
        let now = at("2026-12-02T12:20:00Z");
        assert_eq!(
            bucket_start(HistoryResolution::Hour, now, &india),
            at("2026-12-02T11:30:00Z")
        );
        // The local day started at 00:00 in India: 18:30 UTC the evening before.
        assert_eq!(
            bucket_start(HistoryResolution::Day, now, &india),
            at("2026-12-01T18:30:00Z")
        );
    }

    #[test]
    fn a_day_with_summer_time_is_23_hours_long_and_buckets_do_not_overlap() {
        let zone = berlin();
        let now = at("2026-03-30T10:00:00Z");
        let starts = window(HistoryRange::Month, now, &zone);
        assert_eq!(starts.len(), 30);
        // Midnight of the 28th is 23:00 UTC the evening before. The 29th is 23 hours long, so
        // midnight of the 30th is only 22 hours after the start of the 29th... that is 22:00 UTC.
        assert_eq!(
            starts[27..],
            [
                at("2026-03-27T23:00:00Z"),
                at("2026-03-28T23:00:00Z"),
                at("2026-03-29T22:00:00Z"),
            ]
        );
        assert!(starts.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn hour_buckets_across_the_jump_are_one_after_the_other() {
        let zone = berlin();
        // 01:00 UTC on 2026-03-29 is when clocks jump from 02:00 to 03:00.
        let starts = window(HistoryRange::Day, at("2026-03-29T12:30:00Z"), &zone);
        assert_eq!(starts.len(), 24);
        assert!(starts.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(starts[23], at("2026-03-29T12:00:00Z"));
        assert!(starts.contains(&at("2026-03-29T00:00:00Z")));
        assert!(starts.contains(&at("2026-03-29T01:00:00Z")));
    }

    #[test]
    fn the_window_ends_with_the_bucket_that_holds_now() {
        let now = at("2026-12-02T10:34:56Z");
        let hour = window(HistoryRange::Hour, now, &utc());
        assert_eq!(hour.len(), 60);
        assert_eq!(hour[59], at("2026-12-02T10:34:00Z"));
        assert_eq!(hour[0], at("2026-12-02T09:35:00Z"));

        let year = window(HistoryRange::Year, now, &utc());
        assert_eq!(year.len(), 365);
        assert_eq!(year[364], at("2026-12-02T00:00:00Z"));
    }

    #[test]
    fn a_drain_rolls_minutes_into_hours_and_days() {
        let mut buffer = HistoryBuffer::new();
        buffer.add_pc(
            at("2026-12-02T10:05:10Z"),
            Duration::from_secs(2),
            &[pc_use("chrome", Some("www.youtube.com"), true, 1_000)],
        );
        buffer.add_pc(
            at("2026-12-02T10:06:10Z"),
            Duration::from_secs(2),
            &[pc_use("chrome", Some("www.youtube.com"), true, 500)],
        );
        let batch = buffer.drain(&utc());
        assert!(buffer.is_empty());

        let pc = |resolution, bucket: &str| {
            batch
                .usage
                .iter()
                .find(|row| {
                    row.resolution == resolution
                        && row.scope == Scope::Pc
                        && row.bucket_ms == at(bucket).as_millisecond()
                })
                .map(|row| row.totals)
        };
        let first_minute = pc(HistoryResolution::Minute, "2026-12-02T10:05:00Z").unwrap();
        assert_eq!(first_minute.received, 1_000);
        assert_eq!(first_minute.measured_ms, 2_000);
        let hour = pc(HistoryResolution::Hour, "2026-12-02T10:00:00Z").unwrap();
        assert_eq!((hour.received, hour.sent), (1_500, 150));
        assert_eq!(hour.measured_ms, 4_000);
        let day = pc(HistoryResolution::Day, "2026-12-02T00:00:00Z").unwrap();
        assert_eq!(day.received, 1_500);

        let site_hours: Vec<&NameRow> = batch
            .names
            .iter()
            .filter(|row| row.resolution == HistoryResolution::Hour)
            .collect();
        assert_eq!(site_hours.len(), 2, "one program and one website");
        assert!(site_hours.iter().all(|row| row.received == 1_500));
    }

    #[test]
    fn counts_only_internet_traffic_in_the_internet_scope() {
        let mut buffer = HistoryBuffer::new();
        buffer.add_pc(
            at("2026-12-02T10:05:10Z"),
            SECOND,
            &[
                pc_use("chrome", Some("example.com"), true, 1_000),
                pc_use("chrome", None, true, 200),
                pc_use("printer-driver", None, false, 50),
            ],
        );
        let batch = buffer.drain(&utc());
        let scope = |wanted| {
            batch
                .usage
                .iter()
                .find(|row| row.resolution == HistoryResolution::Minute && row.scope == wanted)
                .unwrap()
                .totals
        };
        assert_eq!(scope(Scope::Pc).received, 1_250);
        assert_eq!(scope(Scope::Internet).received, 1_200);
        let websites: Vec<&NameRow> = batch
            .names
            .iter()
            .filter(|row| {
                row.kind == NameKind::Website && row.resolution == HistoryResolution::Minute
            })
            .collect();
        assert_eq!(
            websites.len(),
            1,
            "an address with no name has no website row"
        );
        assert_eq!(websites[0].name, "example.com");
    }

    #[test]
    fn measured_time_is_kept_even_when_nothing_moved() {
        let mut buffer = HistoryBuffer::new();
        buffer.add_pc(at("2026-12-02T10:05:10Z"), SECOND, &[]);
        buffer.add_watch(at("2026-12-02T10:05:10Z"), Duration::from_secs(5));
        let batch = buffer.drain(&utc());
        assert!(batch.names.is_empty());
        let watch = batch
            .usage
            .iter()
            .find(|row| row.scope == Scope::Watch)
            .unwrap();
        assert_eq!(watch.totals.measured_ms, 5_000);
        assert_eq!(watch.totals.received, 0);
    }

    #[test]
    fn books_a_long_online_span_into_the_minutes_it_covers() {
        let mut buffer = HistoryBuffer::new();
        let phone = DeviceId(2);
        buffer.add_online_span(
            phone,
            at("2026-12-02T10:04:30Z"),
            at("2026-12-02T10:06:10Z"),
        );
        let batch = buffer.drain(&utc());

        let mut minutes: Vec<(i64, u64)> = batch
            .presence
            .iter()
            .filter(|row| row.resolution == HistoryResolution::Minute)
            .map(|row| (row.bucket_ms, row.online_ms))
            .collect();
        minutes.sort_unstable();
        let start = |text: &str| at(text).as_millisecond();
        assert_eq!(
            minutes,
            [
                (start("2026-12-02T10:04:00Z"), 30_000),
                (start("2026-12-02T10:05:00Z"), 60_000),
                (start("2026-12-02T10:06:00Z"), 10_000),
            ]
        );
    }

    #[test]
    fn adds_presence_and_home_traffic() {
        let mut buffer = HistoryBuffer::new();
        let phone = DeviceId(2);
        buffer.add_presence(at("2026-12-02T10:05:10Z"), Duration::from_secs(5), &[phone]);
        buffer.add_presence(at("2026-12-02T10:05:20Z"), Duration::from_secs(5), &[phone]);
        buffer.add_home(
            at("2026-12-02T10:05:20Z"),
            Duration::from_secs(10),
            4_000,
            400,
        );
        let batch = buffer.drain(&utc());

        let minute = batch
            .presence
            .iter()
            .find(|row| row.resolution == HistoryResolution::Minute)
            .unwrap();
        assert_eq!((minute.device_id, minute.online_ms), (phone, 10_000));
        let home = batch
            .usage
            .iter()
            .find(|row| row.scope == Scope::Home && row.resolution == HistoryResolution::Hour)
            .unwrap();
        assert_eq!((home.totals.received, home.totals.sent), (4_000, 400));
        assert_eq!(home.totals.measured_ms, 10_000);
    }

    #[test]
    fn adds_lookups_per_device_by_the_hour_and_the_day_only() {
        let mut buffer = HistoryBuffer::new();
        let (phone, tv) = (DeviceId(2), DeviceId(3));
        let named = |device, name, count| DeviceLookup {
            device,
            name,
            count,
            blocked: 0,
        };
        buffer.add_lookups(
            at("2026-12-02T10:05:30Z"),
            Duration::from_mins(1),
            5,
            0,
            &[named(phone, "example.com", 3), named(tv, "example.com", 1)],
        );
        buffer.add_lookups(
            at("2026-12-02T10:06:30Z"),
            Duration::from_mins(1),
            2,
            0,
            &[named(phone, "example.com", 2)],
        );
        let batch = buffer.drain(&utc());

        assert!(
            batch
                .lookups
                .iter()
                .all(|row| row.resolution != HistoryResolution::Minute),
            "names are not kept by the minute"
        );
        let hour = |device| {
            batch
                .lookups
                .iter()
                .find(|row| row.resolution == HistoryResolution::Hour && row.device_id == device)
                .map(|row| (row.name.as_str(), row.lookups))
        };
        assert_eq!(hour(phone), Some(("example.com", 5)));
        assert_eq!(hour(tv), Some(("example.com", 1)));
        assert_eq!(
            batch
                .lookups
                .iter()
                .filter(|row| row.resolution == HistoryResolution::Day)
                .count(),
            2
        );

        let minutes: Vec<_> = batch
            .sensor
            .iter()
            .filter(|row| row.resolution == HistoryResolution::Minute)
            .map(|row| (row.measured_ms, row.lookups))
            .collect();
        assert_eq!(minutes, vec![(60_000, 5), (60_000, 2)]);
        let hour_row = batch
            .sensor
            .iter()
            .find(|row| row.resolution == HistoryResolution::Hour)
            .unwrap();
        assert_eq!((hour_row.measured_ms, hour_row.lookups), (120_000, 7));
    }

    #[test]
    fn adds_up_what_was_blocked_per_device_and_name_and_in_all() {
        let mut buffer = HistoryBuffer::new();
        let phone = DeviceId(2);
        let named = |name, count, blocked| DeviceLookup {
            device: phone,
            name,
            count,
            blocked,
        };
        buffer.add_lookups(
            at("2026-12-02T10:05:30Z"),
            Duration::from_mins(1),
            10,
            4,
            &[
                named("ads.example.com", 4, 3),
                named("news.example.com", 5, 0),
            ],
        );
        buffer.add_lookups(
            at("2026-12-02T10:06:30Z"),
            Duration::from_mins(1),
            3,
            2,
            &[named("ads.example.com", 2, 2)],
        );
        let batch = buffer.drain(&utc());
        let day = |name: &str| {
            batch
                .lookups
                .iter()
                .find(|row| row.resolution == HistoryResolution::Day && row.name == name)
                .map(|row| (row.lookups, row.blocked))
        };
        assert_eq!(day("ads.example.com"), Some((6, 5)));
        assert_eq!(day("news.example.com"), Some((5, 0)));
        let all = batch
            .sensor
            .iter()
            .find(|row| row.resolution == HistoryResolution::Day)
            .unwrap();
        assert_eq!(
            (all.lookups, all.blocked),
            (13, 6),
            "also what no name tells"
        );
    }

    #[test]
    fn records_listening_time_when_nobody_asked() {
        let mut buffer = HistoryBuffer::new();
        buffer.add_lookups(
            at("2026-12-02T10:05:30Z"),
            Duration::from_mins(1),
            0,
            0,
            &[],
        );
        let batch = buffer.drain(&utc());
        assert!(batch.lookups.is_empty());
        assert_eq!(batch.sensor.len(), 3, "a row per resolution");
        assert!(
            batch
                .sensor
                .iter()
                .all(|row| row.measured_ms == 60_000 && row.lookups == 0)
        );
    }

    #[test]
    fn adds_nothing_when_the_sensor_neither_listened_nor_saw_a_lookup() {
        let mut buffer = HistoryBuffer::new();
        buffer.add_lookups(at("2026-12-02T10:05:30Z"), Duration::ZERO, 0, 0, &[]);
        assert!(buffer.is_empty());
        assert!(buffer.drain(&utc()).is_empty());
    }

    #[test]
    fn stops_naming_new_pairs_at_the_limit_but_keeps_the_total() {
        let mut buffer = HistoryBuffer::new();
        let names: Vec<String> = (0..MAX_LOOKUP_PAIRS_PER_MINUTE + 5)
            .map(|n| format!("site{n}.example.com"))
            .collect();
        let lookups: Vec<_> = names
            .iter()
            .map(|name| DeviceLookup {
                device: DeviceId(2),
                name,
                count: 1,
                blocked: 0,
            })
            .collect();
        buffer.add_lookups(
            at("2026-12-02T10:05:30Z"),
            Duration::ZERO,
            1_000,
            0,
            &lookups,
        );
        let batch = buffer.drain(&utc());
        let hour_names = batch
            .lookups
            .iter()
            .filter(|row| row.resolution == HistoryResolution::Hour)
            .count();
        assert_eq!(hour_names, MAX_LOOKUP_PAIRS_PER_MINUTE);
        let hour = batch
            .sensor
            .iter()
            .find(|row| row.resolution == HistoryResolution::Hour)
            .unwrap();
        assert_eq!(hour.lookups, 1_000);
    }

    #[test]
    fn keeps_at_most_an_hour_of_minutes() {
        let mut buffer = HistoryBuffer::new();
        let start = at("2026-12-02T00:00:00Z").as_millisecond();
        for minute in 0..70 {
            let when = Timestamp::from_millisecond(start + minute * MINUTE_MS).unwrap();
            buffer.add_watch(when, SECOND);
        }
        let batch = buffer.drain(&utc());
        let minutes = batch
            .usage
            .iter()
            .filter(|row| row.resolution == HistoryResolution::Minute)
            .count();
        assert_eq!(minutes, MAX_BUFFERED_MINUTES);
        let oldest = batch.usage.first().unwrap().bucket_ms;
        assert_eq!(
            oldest,
            start + 10 * MINUTE_MS,
            "the oldest ten were dropped"
        );
    }

    #[test]
    fn leaves_names_over_the_limit_out_of_the_rows_but_not_out_of_the_totals() {
        let mut buffer = HistoryBuffer::new();
        let names: Vec<String> = (0..MAX_PROGRAMS_PER_MINUTE + 20)
            .map(|n| format!("program{n}"))
            .collect();
        let uses: Vec<PcUse<'_>> = names
            .iter()
            .map(|name| pc_use(name, None, true, 100))
            .collect();
        buffer.add_pc(at("2026-12-02T10:05:10Z"), SECOND, &uses);
        let batch = buffer.drain(&utc());
        let programs = batch
            .names
            .iter()
            .filter(|row| row.resolution == HistoryResolution::Minute)
            .count();
        assert_eq!(programs, MAX_PROGRAMS_PER_MINUTE);
        let pc = batch
            .usage
            .iter()
            .find(|row| row.scope == Scope::Pc && row.resolution == HistoryResolution::Minute)
            .unwrap();
        assert_eq!(
            pc.totals.received,
            100 * (MAX_PROGRAMS_PER_MINUTE as u64 + 20)
        );
    }

    #[test]
    fn an_empty_buffer_drains_to_an_empty_batch() {
        let mut buffer = HistoryBuffer::new();
        assert!(buffer.drain(&utc()).is_empty());
    }

    #[test]
    fn cutoffs_keep_minutes_for_two_days_and_whole_days_for_the_choice() {
        let now = at("2026-12-02T12:00:00Z");
        let month = cutoffs(now, 30, &utc());
        assert_eq!(
            month.minute_before_ms,
            at("2026-11-30T12:00:00Z").as_millisecond()
        );
        assert_eq!(
            month.hour_before_ms,
            at("2026-11-02T00:00:00Z").as_millisecond()
        );
        assert_eq!(month.day_before_ms, month.hour_before_ms);

        let year = cutoffs(now, 365, &utc());
        assert_eq!(
            year.hour_before_ms,
            at("2026-11-01T00:00:00Z").as_millisecond(),
            "hours are kept for a month at most"
        );
        assert_eq!(
            year.day_before_ms,
            at("2025-12-02T00:00:00Z").as_millisecond()
        );

        let week = cutoffs(now, 7, &utc());
        assert_eq!(
            week.hour_before_ms,
            at("2026-11-25T00:00:00Z").as_millisecond(),
            "seven whole days before today, and today"
        );
    }

    #[test]
    fn cutoffs_cut_at_midnight_of_the_zone_of_the_pc() {
        let zone = berlin();
        // 23:30 in Central Europe on 1 December, 22:30 UTC.
        let now = at("2026-12-01T22:30:00Z");
        assert_eq!(
            cutoffs(now, 7, &zone).day_before_ms,
            at("2026-11-23T23:00:00Z").as_millisecond(),
            "midnight of 24 November in Central Europe"
        );
    }

    #[test]
    fn days_before_counts_calendar_days_across_summer_time() {
        let zone = berlin();
        // Summer time ended on 25 October 2026: that day has 25 hours.
        let today = at("2026-10-31T23:00:00Z");
        assert_eq!(
            days_before(today, 7, &zone),
            at("2026-10-24T22:00:00Z"),
            "midnight of 25 October, still on summer time"
        );
        assert_eq!(days_before(today, 0, &zone), today);
    }

    #[test]
    fn weeks_start_on_monday_at_local_midnight() {
        // Wednesday 2 December 2026.
        assert_eq!(
            week_start(at("2026-12-02T10:30:00Z"), &utc()),
            at("2026-11-30T00:00:00Z")
        );
        // Monday itself, at its first and at its last moment.
        assert_eq!(
            week_start(at("2026-11-30T00:00:00Z"), &utc()),
            at("2026-11-30T00:00:00Z")
        );
        assert_eq!(
            week_start(at("2026-12-06T23:59:59Z"), &utc()),
            at("2026-11-30T00:00:00Z")
        );
        // Sunday still belongs to the week that began on the Monday before.
        assert_eq!(
            week_start(at("2026-12-07T00:00:00Z"), &utc()),
            at("2026-12-07T00:00:00Z")
        );
    }

    #[test]
    fn weeks_start_at_local_midnight_across_summer_time() {
        // Summer time ended on Sunday 25 October 2026. Wednesday 28 October, 11:00 local.
        assert_eq!(
            week_start(at("2026-10-28T10:00:00Z"), &berlin()),
            at("2026-10-25T23:00:00Z"),
            "midnight of Monday 26 October, on winter time"
        );
        // Tuesday 27 October, 00:30 local, is still Monday's week.
        assert_eq!(
            week_start(at("2026-10-26T23:30:00Z"), &berlin()),
            at("2026-10-25T23:00:00Z")
        );
        // Sunday 25 October, 12:00: the week began on Monday 19 October, still on summer time.
        assert_eq!(
            week_start(at("2026-10-25T11:00:00Z"), &berlin()),
            at("2026-10-18T22:00:00Z")
        );
    }

    #[test]
    fn blocked_buckets_fill_gaps_with_zeros_and_keep_what_the_name_server_counted() {
        let starts = window(HistoryRange::Day, at("2026-12-02T10:30:00Z"), &utc());
        let row = |bucket: &str, lookups, blocked, measured_ms| SensorRow {
            resolution: HistoryResolution::Hour,
            bucket_ms: at(bucket).as_millisecond(),
            measured_ms,
            lookups,
            blocked,
        };
        let buckets = blocked_buckets(
            &starts,
            &[
                row("2026-12-02T10:00:00Z", 40, 7, 3_600_000),
                row("2020-01-01T00:00:00Z", 5, 5, 5),
            ],
        );
        assert_eq!(buckets.len(), 24);
        let last = &buckets[23];
        assert_eq!(last.start, at("2026-12-02T10:00:00Z"));
        assert_eq!((last.lookups, last.blocked), (40, 7));
        assert_eq!(last.measured_seconds, 3_600);
        assert_eq!(
            (
                buckets[0].lookups,
                buckets[0].blocked,
                buckets[0].measured_seconds
            ),
            (0, 0, 0),
            "a bucket nothing listened in is zeros, so it can be drawn as not measured"
        );
    }

    #[test]
    fn usage_buckets_fill_gaps_with_zeros_and_ignore_rows_outside_the_window() {
        let starts = window(HistoryRange::Day, at("2026-12-02T10:30:00Z"), &utc());
        let row = |bucket: &str, scope, received, measured_ms| UsageRow {
            resolution: HistoryResolution::Hour,
            bucket_ms: at(bucket).as_millisecond(),
            scope,
            totals: Totals {
                received,
                sent: 1,
                measured_ms,
            },
        };
        let buckets = usage_buckets(
            &starts,
            &[
                row("2026-12-02T10:00:00Z", Scope::Pc, 900, 3_600_000),
                row("2026-12-02T10:00:00Z", Scope::Watch, 0, 3_000_000),
                row("2026-12-02T09:00:00Z", Scope::Home, 50, 1_500),
                row("2020-01-01T00:00:00Z", Scope::Pc, 5, 5),
            ],
        );
        assert_eq!(buckets.len(), 24);
        let last = &buckets[23];
        assert_eq!(last.start, at("2026-12-02T10:00:00Z"));
        assert_eq!(last.this_pc_received_bytes, 900);
        assert_eq!(last.this_pc_measured_seconds, 3_600);
        assert_eq!(last.watched_seconds, 3_000);
        let before = &buckets[22];
        assert_eq!(before.home_received_bytes, 50);
        assert_eq!(before.home_measured_seconds, 2, "1.5 s rounds to 2");
        assert_eq!(buckets[0].this_pc_measured_seconds, 0);
        assert_eq!(buckets[0].this_pc_received_bytes, 0);
    }

    #[test]
    fn presence_is_listed_per_device_in_the_order_of_the_window() {
        let starts = window(HistoryRange::Day, at("2026-12-02T10:30:00Z"), &utc());
        let row = |bucket: &str, device, online_ms| PresenceRow {
            resolution: HistoryResolution::Hour,
            bucket_ms: at(bucket).as_millisecond(),
            device_id: DeviceId(device),
            online_ms,
        };
        let by_device = presence_by_device(
            &starts,
            &[
                row("2026-12-02T10:00:00Z", 2, 1_800_000),
                row("2026-12-02T09:00:00Z", 2, 3_600_000),
                row("2026-12-02T10:00:00Z", 3, 60_000),
                row("1999-01-01T00:00:00Z", 4, 60_000),
            ],
        );
        assert_eq!(
            by_device.len(),
            2,
            "a row outside the window adds no device"
        );
        let phone = &by_device[&DeviceId(2)];
        assert_eq!(phone.len(), 24);
        assert_eq!(phone[22], 3_600);
        assert_eq!(phone[23], 1_800);
        assert_eq!(phone[0], 0);
    }

    #[test]
    fn scope_names_round_trip() {
        for scope in Scope::ALL {
            assert_eq!(Scope::parse(scope.as_str()), Some(scope));
        }
        assert_eq!(Scope::parse("other"), None);
    }
}
