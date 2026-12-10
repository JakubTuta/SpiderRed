//! The week report and the insights built on it (ADR-026).
//!
//! Everything here is a pure function: the caller reads the history, the devices and the
//! settings and says what time it is. The rules are plain `if`s with named thresholds, so a
//! person can read why a sentence appeared. The words come from [`crate::plain`].

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::alerts::ToastText;
use crate::api::{
    AboutSource, Device, HistoryResolution, Insight, InsightAction, InsightKind, InsightPage,
    InsightTone, NamedUsage, Settings, UsageTotals, WeekComparison, WeekReport, WeekTotals,
};
use crate::history::{Scope, UsageRow, bucket_start, days_before};
use crate::plain;

/// How many insights are shown at most.
pub(crate) const MAX_INSIGHTS: usize = 5;

/// How many programs, websites and device names the week report lists.
const TOP_SHOWN: usize = 3;

/// How many new device names the week report lists.
const NEW_DEVICES_SHOWN: usize = 5;

/// Two weeks are compared only when each was watched and measured at least this long.
const MIN_COMPARE_SECONDS: u64 = 2 * 86_400;

/// A week with less than this much watched time is called partly watched.
const MIN_WATCHED_SECONDS: u64 = 2 * 86_400;

/// A week with at least this many bytes is a big one (500 MB). Smaller changes are not news.
const BIG_WEEK_BYTES: u64 = 500_000_000;

/// How big a change from the week before must be to say so, in percent.
const BIG_CHANGE_PERCENT: i32 = 50;

/// One program must have used at least this share of the week to be named, in percent.
const ONE_PROGRAM_SHARE_PERCENT: u64 = 60;

/// This PC uploads a lot from this many bytes (1 GB) on, and from this share of its traffic.
const MANY_UPLOADS_BYTES: u64 = 1_000_000_000;
const MANY_UPLOADS_SHARE_PERCENT: u64 = 40;

/// Updates use a lot from this many bytes (1 GB) on.
const UPDATES_BYTES: u64 = 1_000_000_000;

/// The seven whole days before today and the seven before them, in the time zone of the PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeekWindow {
    /// The start of the first day of the week before.
    pub before_from: Timestamp,
    /// The start of the first day of this week.
    pub from: Timestamp,
    /// The start of today. This week ends here, and today is not counted.
    pub to: Timestamp,
}

/// The weeks as of `now`: today is not over, so it is left out.
pub fn week_window(now: Timestamp, zone: &TimeZone) -> WeekWindow {
    let to = bucket_start(HistoryResolution::Day, now, zone);
    WeekWindow {
        before_from: days_before(to, 14, zone),
        from: days_before(to, 7, zone),
        to,
    }
}

/// Adds up the day rows that start from `from` (included) to `to` (not included).
pub(crate) fn week_totals(rows: &[UsageRow], from: Timestamp, to: Timestamp) -> WeekTotals {
    let (from_ms, to_ms) = (from.as_millisecond(), to.as_millisecond());
    let mut week = WeekTotals::default();
    for row in rows {
        if row.resolution != HistoryResolution::Day
            || row.bucket_ms < from_ms
            || row.bucket_ms >= to_ms
        {
            continue;
        }
        let seconds = row.totals.measured_ms / 1000;
        match row.scope {
            Scope::Watch => week.watched_seconds = week.watched_seconds.saturating_add(seconds),
            Scope::Pc => add(&mut week.this_pc, row),
            Scope::Home => add(&mut week.home, row),
            Scope::Internet => {}
        }
    }
    week
}

fn add(totals: &mut UsageTotals, row: &UsageRow) {
    totals.received_bytes = totals.received_bytes.saturating_add(row.totals.received);
    totals.sent_bytes = totals.sent_bytes.saturating_add(row.totals.sent);
    totals.measured_seconds = totals
        .measured_seconds
        .saturating_add(row.totals.measured_ms / 1000);
}

/// What the week report is built from. The caller has read all of it.
#[derive(Debug, Clone, Copy)]
pub struct WeekInput<'a> {
    /// The weeks.
    pub window: WeekWindow,
    /// Day rows that cover both weeks. Rows outside them are ignored.
    pub rows: &'a [UsageRow],
    /// How many days the user keeps history for.
    pub history_days: u16,
    /// The programs of this week, busiest first, with their words.
    pub top_programs: &'a [NamedUsage],
    /// The websites of this week, grouped by service, busiest first.
    pub top_websites: &'a [NamedUsage],
    /// Every known device.
    pub devices: &'a [Device],
}

/// Builds the week report.
pub fn week_report(input: &WeekInput<'_>) -> WeekReport {
    let WeekWindow {
        before_from,
        from,
        to,
    } = input.window;
    let this_week = week_totals(input.rows, from, to);
    // The week before is kept only when the user keeps history for two weeks or more.
    let week_before =
        (input.history_days >= 14).then(|| week_totals(input.rows, before_from, from));
    let comparison = week_before.map_or(WeekComparison::NotKept, |before| {
        compare(&this_week, &before)
    });
    let (new_devices, new_device_count) = new_devices(input.devices, from, to);
    WeekReport {
        from,
        to,
        this_week,
        week_before,
        comparison,
        top_programs: input.top_programs.iter().take(TOP_SHOWN).cloned().collect(),
        top_websites: input.top_websites.iter().take(TOP_SHOWN).cloned().collect(),
        new_devices,
        new_device_count,
    }
}

/// How much more or less data this PC used per measured second. Only when both weeks were
/// watched and measured long enough, and the week before had traffic to compare with.
fn compare(this_week: &WeekTotals, before: &WeekTotals) -> WeekComparison {
    let enough = |week: &WeekTotals| {
        week.watched_seconds >= MIN_COMPARE_SECONDS
            && week.this_pc.measured_seconds >= MIN_COMPARE_SECONDS
    };
    let (this_bytes, this_seconds) = (
        total(&this_week.this_pc),
        this_week.this_pc.measured_seconds,
    );
    let (before_bytes, before_seconds) = (total(&before.this_pc), before.this_pc.measured_seconds);
    if !enough(this_week) || !enough(before) || before_bytes == 0 {
        return WeekComparison::TooLittleMeasured;
    }
    // this / before, as rates per measured second, in whole percent (halves go up).
    let top = u128::from(this_bytes) * u128::from(before_seconds) * 200;
    let bottom = u128::from(before_bytes) * u128::from(this_seconds);
    if bottom == 0 {
        return WeekComparison::TooLittleMeasured;
    }
    let ratio_percent = (top + bottom) / (2 * bottom);
    let change = i128::try_from(ratio_percent).unwrap_or(i128::MAX) - 100;
    WeekComparison::Compared {
        percent: i32::try_from(change).unwrap_or(i32::MAX),
    }
}

fn total(usage: &UsageTotals) -> u64 {
    usage.received_bytes.saturating_add(usage.sent_bytes)
}

/// Devices seen for the first time from `from` to `to`, oldest first. Nothing when SpiderRed
/// itself is newer than the week: then every device would be "new".
fn new_devices(devices: &[Device], from: Timestamp, to: Timestamp) -> (Vec<String>, u32) {
    let history_is_older = devices.iter().any(|device| device.first_seen < from);
    if !history_is_older {
        return (Vec::new(), 0);
    }
    let mut fresh: Vec<&Device> = devices
        .iter()
        .filter(|device| {
            !device.is_router
                && !device.is_this_pc
                && device.first_seen >= from
                && device.first_seen < to
        })
        .collect();
    fresh.sort_by_key(|device| device.first_seen);
    let count = u32::try_from(fresh.len()).unwrap_or(u32::MAX);
    let names = fresh
        .iter()
        .take(NEW_DEVICES_SHOWN)
        .map(|device| device.name.clone())
        .collect();
    (names, count)
}

/// The weekly summary needs at least this much watched time: a week SpiderRed barely saw has
/// nothing worth a notification.
const DIGEST_MIN_WATCHED_SECONDS: u64 = 86_400;

/// The words of the weekly notification, built from the same report as the card. `None` when
/// SpiderRed watched less than a day: then there is nothing true to say.
pub fn digest_text(report: &WeekReport) -> Option<ToastText> {
    if report.this_week.watched_seconds < DIGEST_MIN_WATCHED_SECONDS {
        return None;
    }
    let pc = report.this_week.this_pc;
    let mut sentences = Vec::new();
    if pc.measured_seconds > 0 {
        let compared = match report.comparison {
            WeekComparison::Compared { percent } => {
                format!(", {}", plain::compared(percent, "", "the week before"))
            }
            WeekComparison::NotKept | WeekComparison::TooLittleMeasured => String::new(),
        };
        sentences.push(format!(
            "This PC used {} in the last 7 days{compared}.",
            plain::bytes(total(&pc))
        ));
    } else {
        sentences.push(format!(
            "SpiderRed watched your network for {} of the last 7 days.",
            plain::duration(report.this_week.watched_seconds)
        ));
    }
    if report.new_device_count > 0 {
        sentences.push(format!(
            "{} joined.",
            plain::plural(u64::from(report.new_device_count), "new device")
        ));
    }
    sentences.push("Open SpiderRed to see more.".to_owned());
    let body = sentences.join(" ");
    Some(ToastText {
        title: "Your week on the network".to_owned(),
        body,
    })
}

/// What the insights are decided from.
#[derive(Debug, Clone, Copy)]
pub struct InsightFacts<'a> {
    /// The week.
    pub report: &'a WeekReport,
    /// The settings.
    pub settings: &'a Settings,
    /// Every known device.
    pub devices: &'a [Device],
    /// Whether bytes per program can be measured right now.
    pub traffic_available: bool,
    /// Bytes that programs and websites of the "updates" kind used this week.
    pub updates_bytes: u64,
}

/// What is worth a look: news first, then tips, at most [`MAX_INSIGHTS`].
pub fn insights(facts: &InsightFacts<'_>) -> Vec<Insight> {
    let mut found = Vec::new();
    found.extend(new_devices_news(facts.report));
    found.extend(change_news(facts.report));
    found.extend(one_program_news(facts.report));
    found.extend(many_uploads_news(facts.report));
    found.extend(updates_news(facts.updates_bytes));
    found.extend(partly_watched_tip(facts.report));
    found.extend(per_program_tip(facts.traffic_available));
    found.extend(unnamed_devices_tip(facts));
    found.extend(search_off_tip(facts.settings.discovery_enabled));
    found.truncate(MAX_INSIGHTS);
    found
}

fn insight(
    kind: InsightKind,
    tone: InsightTone,
    title: String,
    body: String,
    action: Option<(&str, InsightPage)>,
) -> Insight {
    Insight {
        kind,
        tone,
        title,
        body,
        action: action.map(|(label, page)| InsightAction {
            label: label.to_owned(),
            page,
        }),
    }
}

fn new_devices_news(report: &WeekReport) -> Option<Insight> {
    if report.new_device_count == 0 {
        return None;
    }
    let count = u64::from(report.new_device_count);
    let shown = u64::try_from(report.new_devices.len()).unwrap_or(u64::MAX);
    let names = if count > shown {
        format!(
            "{}, and {} more",
            report.new_devices.join(", "),
            count - shown
        )
    } else {
        plain::list(&report.new_devices)
    };
    Some(insight(
        InsightKind::NewDevices,
        InsightTone::News,
        format!("{} this week", plain::plural(count, "new device")),
        format!(
            "SpiderRed saw {names} for the first time. If you do not know a device, look at it on the Devices page."
        ),
        Some(("Open Devices", InsightPage::Devices)),
    ))
}

fn change_news(report: &WeekReport) -> Option<Insight> {
    let WeekComparison::Compared { percent } = report.comparison else {
        return None;
    };
    let this_bytes = total(&report.this_week.this_pc);
    let before_bytes = report
        .week_before
        .map_or(0, |before| total(&before.this_pc));
    let (kind, title, big_enough) = if percent >= BIG_CHANGE_PERCENT {
        (
            InsightKind::MoreDataThanUsual,
            "This PC used more data than usual",
            this_bytes >= BIG_WEEK_BYTES,
        )
    } else if percent <= -BIG_CHANGE_PERCENT {
        (
            InsightKind::LessDataThanUsual,
            "This PC used less data than usual",
            before_bytes >= BIG_WEEK_BYTES,
        )
    } else {
        return None;
    };
    if !big_enough {
        return None;
    }
    Some(insight(
        kind,
        InsightTone::News,
        title.to_owned(),
        format!(
            "This PC used {} this week, {} ({}).",
            plain::bytes(this_bytes),
            plain::compared(percent, " per hour", "the week before"),
            plain::bytes(before_bytes),
        ),
        Some(("Open History", InsightPage::History)),
    ))
}

fn one_program_news(report: &WeekReport) -> Option<Insight> {
    let week_bytes = total(&report.this_week.this_pc);
    let top = report.top_programs.first()?;
    let top_bytes = top.received_bytes.saturating_add(top.sent_bytes);
    if week_bytes < BIG_WEEK_BYTES
        || top_bytes.saturating_mul(100) < week_bytes.saturating_mul(ONE_PROGRAM_SHARE_PERCENT)
    {
        return None;
    }
    let name = top
        .about
        .as_ref()
        .filter(|about| about.source == AboutSource::Directory)
        .map_or(top.name.as_str(), |about| about.title.as_str());
    let share = (top_bytes.saturating_mul(100) + week_bytes / 2) / week_bytes;
    Some(insight(
        InsightKind::OneProgramUsedMost,
        InsightTone::News,
        format!("{name} used most of your data"),
        format!(
            "{name} used {}, about {share}% of what this PC used this week.",
            plain::bytes(top_bytes)
        ),
        Some(("Open History", InsightPage::History)),
    ))
}

fn many_uploads_news(report: &WeekReport) -> Option<Insight> {
    let pc = report.this_week.this_pc;
    let sent = pc.sent_bytes;
    if sent < MANY_UPLOADS_BYTES
        || sent.saturating_mul(100) < total(&pc).saturating_mul(MANY_UPLOADS_SHARE_PERCENT)
    {
        return None;
    }
    Some(insight(
        InsightKind::ManyUploads,
        InsightTone::News,
        "This PC uploaded a lot".to_owned(),
        format!(
            "{} went out of this PC this week. Backups, photo sync and video calls do this. It is normal if you use them.",
            plain::bytes(sent)
        ),
        Some(("Open History", InsightPage::History)),
    ))
}

fn updates_news(updates_bytes: u64) -> Option<Insight> {
    if updates_bytes < UPDATES_BYTES {
        return None;
    }
    Some(insight(
        InsightKind::UpdatesUsedALot,
        InsightTone::News,
        "Updates used a lot of data".to_owned(),
        format!(
            "Windows and your programs downloaded {} of updates this week. Updates fix problems, so this is usually good.",
            plain::bytes(updates_bytes)
        ),
        Some(("Open History", InsightPage::History)),
    ))
}

fn partly_watched_tip(report: &WeekReport) -> Option<Insight> {
    let watched = report.this_week.watched_seconds;
    if watched == 0 || watched >= MIN_WATCHED_SECONDS {
        return None;
    }
    Some(insight(
        InsightKind::PartlyWatched,
        InsightTone::Tip,
        "SpiderRed watched only part of the week".to_owned(),
        format!(
            "It was running for {} of the last 7 days, so the numbers are lower than the truth. SpiderRed keeps watching when you close its window.",
            plain::duration(watched)
        ),
        None,
    ))
}

fn per_program_tip(traffic_available: bool) -> Option<Insight> {
    if traffic_available {
        return None;
    }
    Some(insight(
        InsightKind::PerProgramUnavailable,
        InsightTone::Tip,
        "We cannot see which programs use data".to_owned(),
        "To count data for each program, SpiderRed's background helper has to be running. It is not running right now.".to_owned(),
        Some(("Read about the helper", InsightPage::Help)),
    ))
}

fn unnamed_devices_tip(facts: &InsightFacts<'_>) -> Option<Insight> {
    if !facts.settings.discovery_enabled {
        return None;
    }
    let unnamed = facts
        .devices
        .iter()
        .filter(|device| {
            !device.is_router
                && !device.is_this_pc
                && device.user_name.is_none()
                && device.discovered_name.is_none()
        })
        .count();
    if unnamed == 0 {
        return None;
    }
    Some(insight(
        InsightKind::UnnamedDevices,
        InsightTone::Tip,
        format!(
            "{} without a name",
            plain::plural(u64::try_from(unnamed).unwrap_or(u64::MAX), "device")
        ),
        "Names make the list easier to read. Open a device and choose Rename.".to_owned(),
        Some(("Open Devices", InsightPage::Devices)),
    ))
}

fn search_off_tip(discovery_enabled: bool) -> Option<Insight> {
    if discovery_enabled {
        return None;
    }
    Some(insight(
        InsightKind::SearchOff,
        InsightTone::Tip,
        "See every device at home".to_owned(),
        "Turn on Search my network and SpiderRed asks your network who is there. The questions stay inside your home.".to_owned(),
        Some(("Open Settings", InsightPage::Settings)),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{About, DeviceKind, ServiceCategory};
    use crate::history::Totals;

    /// Words that scare people for no reason (CLAUDE.md section 9).
    const FEAR_WORDS: [&str; 8] = [
        "threat",
        "attack",
        "danger",
        "hack",
        "virus",
        "malware",
        "warning",
        "suspicious",
    ];

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn utc() -> TimeZone {
        TimeZone::UTC
    }

    /// Central Europe: UTC+1, UTC+2 in summer. Summer time ended on 2026-10-25.
    fn berlin() -> TimeZone {
        TimeZone::posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap()
    }

    fn row(day: &str, scope: Scope, received: u64, sent: u64, measured_seconds: u64) -> UsageRow {
        UsageRow {
            resolution: HistoryResolution::Day,
            bucket_ms: at(day).as_millisecond(),
            scope,
            totals: Totals {
                received,
                sent,
                measured_ms: measured_seconds * 1000,
            },
        }
    }

    fn device(name: &str, first_seen: &str) -> Device {
        Device {
            id: 1,
            mac: "00:00:00:00:00:01".into(),
            other_macs: vec![],
            name: name.into(),
            user_name: None,
            discovered_name: None,
            model: None,
            vendor: None,
            kind: DeviceKind::Unknown,
            is_router: false,
            is_this_pc: false,
            uses_private_address: false,
            online: true,
            ips: vec![],
            first_seen: at(first_seen),
            last_seen: at(first_seen),
            link: None,
        }
    }

    fn week(watched: u64, received: u64, sent: u64, measured: u64) -> WeekTotals {
        WeekTotals {
            watched_seconds: watched,
            this_pc: UsageTotals {
                received_bytes: received,
                sent_bytes: sent,
                measured_seconds: measured,
            },
            home: UsageTotals::default(),
        }
    }

    const WEEK: u64 = 7 * 86_400;

    /// A week report with nothing special in it: watched and measured all week, nothing used.
    fn quiet_report() -> WeekReport {
        WeekReport {
            from: at("2026-11-25T00:00:00Z"),
            to: at("2026-12-02T00:00:00Z"),
            this_week: week(WEEK, 0, 0, WEEK),
            week_before: None,
            comparison: WeekComparison::NotKept,
            top_programs: vec![],
            top_websites: vec![],
            new_devices: vec![],
            new_device_count: 0,
        }
    }

    fn settings(search: bool) -> Settings {
        Settings {
            discovery_enabled: search,
            ..Settings::default()
        }
    }

    /// Facts with nothing to say: search is on, traffic is measured, there are no devices.
    fn facts<'a>(report: &'a WeekReport, settings: &'a Settings) -> InsightFacts<'a> {
        InsightFacts {
            report,
            settings,
            devices: &[],
            traffic_available: true,
            updates_bytes: 0,
        }
    }

    fn kinds(facts: &InsightFacts<'_>) -> Vec<InsightKind> {
        insights(facts).iter().map(|item| item.kind).collect()
    }

    fn named(name: &str, bytes: u64) -> NamedUsage {
        NamedUsage {
            name: name.to_owned(),
            received_bytes: bytes,
            sent_bytes: 0,
            about: None,
            includes: vec![],
        }
    }

    // The weeks

    #[test]
    fn takes_the_seven_whole_days_before_today_and_the_seven_before() {
        let window = week_window(at("2026-12-02T10:00:00Z"), &utc());
        assert_eq!(
            window.to,
            at("2026-12-02T00:00:00Z"),
            "today is not counted"
        );
        assert_eq!(window.from, at("2026-11-25T00:00:00Z"));
        assert_eq!(window.before_from, at("2026-11-18T00:00:00Z"));
    }

    #[test]
    fn cuts_weeks_at_local_midnight_across_summer_time() {
        // Monday 2 November 2026, 11:00 in Central Europe.
        let window = week_window(at("2026-11-02T10:00:00Z"), &berlin());
        assert_eq!(window.to, at("2026-11-01T23:00:00Z"));
        assert_eq!(
            window.from,
            at("2026-10-25T23:00:00Z"),
            "midnight of 26 October"
        );
        assert_eq!(
            window.before_from,
            at("2026-10-18T22:00:00Z"),
            "midnight of 19 October, still on summer time"
        );
    }

    #[test]
    fn adds_up_the_days_of_the_week_and_nothing_else() {
        let rows = [
            row("2026-11-24T00:00:00Z", Scope::Pc, 1_000_000, 0, 86_400),
            row("2026-11-25T00:00:00Z", Scope::Pc, 100, 10, 86_400),
            row("2026-11-25T00:00:00Z", Scope::Watch, 0, 0, 86_400),
            row("2026-11-25T00:00:00Z", Scope::Home, 7, 3, 3_600),
            row("2026-11-25T00:00:00Z", Scope::Internet, 55, 55, 3_600),
            row("2026-12-01T00:00:00Z", Scope::Pc, 200, 20, 86_400),
            row("2026-12-02T00:00:00Z", Scope::Pc, 9_000_000, 0, 3_600),
            UsageRow {
                resolution: HistoryResolution::Hour,
                ..row("2026-11-26T00:00:00Z", Scope::Pc, 5_000_000, 0, 3_600)
            },
        ];
        let totals = week_totals(
            &rows,
            at("2026-11-25T00:00:00Z"),
            at("2026-12-02T00:00:00Z"),
        );
        assert_eq!(totals.watched_seconds, 86_400);
        assert_eq!(totals.this_pc.received_bytes, 300);
        assert_eq!(totals.this_pc.sent_bytes, 30);
        assert_eq!(totals.this_pc.measured_seconds, 2 * 86_400);
        assert_eq!(totals.home.received_bytes, 7);
        assert_eq!(totals.home.measured_seconds, 3_600);
    }

    fn input<'a>(rows: &'a [UsageRow], history_days: u16, devices: &'a [Device]) -> WeekInput<'a> {
        WeekInput {
            window: week_window(at("2026-12-02T10:00:00Z"), &utc()),
            rows,
            history_days,
            top_programs: &[],
            top_websites: &[],
            devices,
        }
    }

    /// Day rows of two weeks: this PC used `before` bytes in the week before, measured for
    /// `before_days` days, and `now` bytes this week, measured for `now_days` days.
    fn two_weeks(before: u64, now: u64, before_days: i64, now_days: i64) -> Vec<UsageRow> {
        let mut rows = Vec::new();
        for (days, first, bytes) in [
            (before_days, "2026-11-18", before),
            (now_days, "2026-11-25", now),
        ] {
            let start = at(&format!("{first}T00:00:00Z")).as_millisecond();
            for day in 0..days {
                for (scope, amount) in [(Scope::Watch, 0), (Scope::Pc, bytes / days.unsigned_abs())]
                {
                    rows.push(UsageRow {
                        resolution: HistoryResolution::Day,
                        bucket_ms: start + day * 86_400_000,
                        scope,
                        totals: Totals {
                            received: amount,
                            sent: 0,
                            measured_ms: 86_400_000,
                        },
                    });
                }
            }
        }
        rows
    }

    #[test]
    fn compares_this_week_with_the_week_before() {
        let rows = two_weeks(3_500_000_000, 7_000_000_000, 7, 7);
        let report = week_report(&input(&rows, 30, &[]));
        assert_eq!(report.comparison, WeekComparison::Compared { percent: 100 });
        assert_eq!(report.this_week.this_pc.received_bytes, 7_000_000_000);
        assert_eq!(
            report
                .week_before
                .map(|before| before.this_pc.received_bytes),
            Some(3_500_000_000)
        );
        assert_eq!(report.from, at("2026-11-25T00:00:00Z"));
        assert_eq!(report.to, at("2026-12-02T00:00:00Z"));
    }

    #[test]
    fn compares_per_measured_time_so_a_week_with_the_pc_off_is_fair() {
        // The week before: 1 GB over two measured days. This week: 7 GB over seven days.
        let rows = two_weeks(1_000_000_000, 7_000_000_000, 2, 7);
        let report = week_report(&input(&rows, 30, &[]));
        assert_eq!(report.comparison, WeekComparison::Compared { percent: 100 });
    }

    #[test]
    fn rounds_the_change_to_a_whole_percent() {
        let up = two_weeks(2_000_000_000, 3_000_000_000, 7, 7);
        assert_eq!(
            week_report(&input(&up, 30, &[])).comparison,
            WeekComparison::Compared { percent: 50 }
        );
        let down = two_weeks(3_000_000_000, 2_000_000_000, 7, 7);
        assert_eq!(
            week_report(&input(&down, 30, &[])).comparison,
            WeekComparison::Compared { percent: -33 }
        );
    }

    #[test]
    fn says_the_week_before_is_not_kept_when_history_is_kept_for_one_week() {
        let rows = two_weeks(3_500_000_000, 7_000_000_000, 7, 7);
        let report = week_report(&input(&rows, 7, &[]));
        assert_eq!(report.comparison, WeekComparison::NotKept);
        assert_eq!(report.week_before, None);
    }

    #[test]
    fn does_not_compare_a_week_that_was_measured_too_little() {
        for (before_days, now_days) in [(1, 7), (7, 1), (0, 7)] {
            let rows = two_weeks(3_500_000_000, 7_000_000_000, before_days, now_days);
            let report = week_report(&input(&rows, 30, &[]));
            assert_eq!(
                report.comparison,
                WeekComparison::TooLittleMeasured,
                "{before_days} and {now_days} days"
            );
        }
    }

    #[test]
    fn does_not_compare_with_a_week_that_used_nothing() {
        let rows = two_weeks(0, 7_000_000_000, 7, 7);
        assert_eq!(
            week_report(&input(&rows, 30, &[])).comparison,
            WeekComparison::TooLittleMeasured
        );
    }

    #[test]
    fn keeps_the_busiest_three_programs_and_websites() {
        let programs: Vec<NamedUsage> = (0..5).map(|n| named(&format!("p{n}"), 10 - n)).collect();
        let mut with_lists = input(&[], 30, &[]);
        with_lists.top_programs = &programs;
        with_lists.top_websites = &programs[..2];
        let report = week_report(&with_lists);
        assert_eq!(report.top_programs.len(), 3);
        assert_eq!(report.top_websites.len(), 2);
    }

    // New devices

    #[test]
    fn lists_the_devices_first_seen_this_week_and_counts_them_all() {
        let mut router = device("Your router", "2026-11-26T00:00:00Z");
        router.is_router = true;
        let mut this_pc = device("This PC", "2026-11-26T00:00:00Z");
        this_pc.is_this_pc = true;
        let mut devices = vec![
            device("Old phone", "2026-10-01T00:00:00Z"),
            router,
            this_pc,
            device("Before the week", "2026-11-24T23:59:59Z"),
            device("Today", "2026-12-02T08:00:00Z"),
        ];
        let days = [
            "2026-11-25",
            "2026-11-26",
            "2026-11-27",
            "2026-11-28",
            "2026-11-29",
            "2026-11-30",
            "2026-12-01",
        ];
        for (number, day) in days.iter().enumerate() {
            devices.push(device(
                &format!("New {number}"),
                &format!("{day}T12:00:00Z"),
            ));
        }

        let report = week_report(&input(&[], 30, &devices));
        assert_eq!(report.new_device_count, 7);
        assert_eq!(
            report.new_devices,
            ["New 0", "New 1", "New 2", "New 3", "New 4"],
            "oldest first, at most five names"
        );
    }

    #[test]
    fn calls_no_device_new_when_spiderred_itself_is_newer_than_the_week() {
        let devices = [
            device("Phone", "2026-11-28T12:00:00Z"),
            device("TV", "2026-11-29T12:00:00Z"),
        ];
        let report = week_report(&input(&[], 30, &devices));
        assert_eq!(report.new_device_count, 0);
        assert!(report.new_devices.is_empty());
    }

    // The insights

    #[test]
    fn has_nothing_to_say_about_a_quiet_week() {
        let report = quiet_report();
        assert_eq!(kinds(&facts(&report, &settings(true))), []);
    }

    #[test]
    fn names_the_new_devices() {
        let mut report = quiet_report();
        report.new_devices = vec!["Pixel 7".to_owned(), "Living room TV".to_owned()];
        report.new_device_count = 2;
        let found = insights(&facts(&report, &settings(true)));
        let first = found.first().unwrap();
        assert_eq!(first.kind, InsightKind::NewDevices);
        assert_eq!(first.tone, InsightTone::News);
        assert_eq!(first.title, "2 new devices this week");
        assert!(
            first.body.contains("Pixel 7 and Living room TV"),
            "{}",
            first.body
        );
        assert_eq!(
            first.action.as_ref().map(|a| a.page),
            Some(InsightPage::Devices)
        );

        report.new_devices = vec!["A".to_owned()];
        report.new_device_count = 1;
        let one = insights(&facts(&report, &settings(true)));
        assert_eq!(one.first().unwrap().title, "1 new device this week");

        report.new_devices = ["A", "B", "C", "D", "E"].map(String::from).to_vec();
        report.new_device_count = 8;
        let many = insights(&facts(&report, &settings(true)));
        assert!(
            many.first()
                .unwrap()
                .body
                .contains("A, B, C, D, E, and 3 more")
        );
    }

    #[test]
    fn says_when_this_pc_used_much_more_or_much_less_than_the_week_before() {
        let mut report = quiet_report();
        report.this_week = week(WEEK, 6_000_000_000, 0, WEEK);
        report.week_before = Some(week(WEEK, 3_000_000_000, 0, WEEK));
        report.comparison = WeekComparison::Compared { percent: 100 };
        let found = insights(&facts(&report, &settings(true)));
        assert_eq!(found.first().unwrap().kind, InsightKind::MoreDataThanUsual);
        assert_eq!(
            found.first().unwrap().body,
            "This PC used 6.0 GB this week, about 100% more per hour than the week before (3.0 GB)."
        );

        report.this_week = week(WEEK, 1_000_000_000, 0, WEEK);
        report.week_before = Some(week(WEEK, 3_000_000_000, 0, WEEK));
        report.comparison = WeekComparison::Compared { percent: -67 };
        let found = insights(&facts(&report, &settings(true)));
        assert_eq!(found.first().unwrap().kind, InsightKind::LessDataThanUsual);
        assert!(found.first().unwrap().body.contains("about 67% less"));
    }

    #[test]
    fn stays_quiet_about_a_small_change_or_a_small_week() {
        let mut report = quiet_report();
        report.week_before = Some(week(WEEK, 3_000_000_000, 0, WEEK));
        report.this_week = week(WEEK, 4_000_000_000, 0, WEEK);
        report.comparison = WeekComparison::Compared { percent: 49 };
        assert_eq!(kinds(&facts(&report, &settings(true))), []);

        // A big change of very little data is not news.
        report.this_week = week(WEEK, 30_000_000, 0, WEEK);
        report.week_before = Some(week(WEEK, 10_000_000, 0, WEEK));
        report.comparison = WeekComparison::Compared { percent: 200 };
        assert_eq!(kinds(&facts(&report, &settings(true))), []);
        report.this_week = week(WEEK, 10_000_000, 0, WEEK);
        report.week_before = Some(week(WEEK, 30_000_000, 0, WEEK));
        report.comparison = WeekComparison::Compared { percent: -67 };
        assert_eq!(kinds(&facts(&report, &settings(true))), []);

        for comparison in [WeekComparison::NotKept, WeekComparison::TooLittleMeasured] {
            report.comparison = comparison;
            assert_eq!(kinds(&facts(&report, &settings(true))), []);
        }
    }

    #[test]
    fn names_a_program_that_used_most_of_the_data() {
        let mut report = quiet_report();
        report.this_week = week(WEEK, 10_000_000_000, 0, WEEK);
        report.top_programs = vec![
            named("hellotool", 7_000_000_000),
            named("other", 1_000_000_000),
        ];
        let found = insights(&facts(&report, &settings(true)));
        let first = found.first().unwrap();
        assert_eq!(first.kind, InsightKind::OneProgramUsedMost);
        assert_eq!(first.title, "hellotool used most of your data");
        assert_eq!(
            first.body,
            "hellotool used 7.0 GB, about 70% of what this PC used this week."
        );

        // The common name is used when SpiderRed knows the program, not a name a file claims.
        let about = |source| About {
            title: "Microsoft Edge".to_owned(),
            category: Some(ServiceCategory::Browser),
            explanation: None,
            made_by: None,
            source,
        };
        report.top_programs = vec![NamedUsage {
            about: Some(about(crate::api::AboutSource::Directory)),
            ..named("msedge", 7_000_000_000)
        }];
        let found = insights(&facts(&report, &settings(true)));
        assert_eq!(
            found.first().unwrap().title,
            "Microsoft Edge used most of your data"
        );
        report.top_programs = vec![NamedUsage {
            about: Some(about(crate::api::AboutSource::ProgramFile)),
            ..named("msedge", 7_000_000_000)
        }];
        let found = insights(&facts(&report, &settings(true)));
        assert_eq!(
            found.first().unwrap().title,
            "msedge used most of your data"
        );
    }

    #[test]
    fn stays_quiet_when_no_program_stands_out() {
        let mut report = quiet_report();
        report.this_week = week(WEEK, 10_000_000_000, 0, WEEK);
        report.top_programs = vec![named("a", 5_900_000_000), named("b", 4_000_000_000)];
        assert_eq!(kinds(&facts(&report, &settings(true))), []);

        // Most of a small week is not news.
        report.this_week = week(WEEK, 100_000_000, 0, WEEK);
        report.top_programs = vec![named("a", 90_000_000)];
        assert_eq!(kinds(&facts(&report, &settings(true))), []);
    }

    #[test]
    fn says_when_this_pc_uploaded_a_lot() {
        let mut report = quiet_report();
        report.this_week = week(WEEK, 2_000_000_000, 1_500_000_000, WEEK);
        let found = insights(&facts(&report, &settings(true)));
        assert_eq!(found.first().unwrap().kind, InsightKind::ManyUploads);
        assert!(found.first().unwrap().body.starts_with("1.5 GB went out"));

        // Much, but a small share of a very big week.
        report.this_week = week(WEEK, 20_000_000_000, 1_500_000_000, WEEK);
        assert_eq!(kinds(&facts(&report, &settings(true))), []);
        // A big share of a small amount.
        report.this_week = week(WEEK, 200_000_000, 800_000_000, WEEK);
        assert_eq!(kinds(&facts(&report, &settings(true))), []);
    }

    #[test]
    fn says_when_updates_used_a_lot() {
        let report = quiet_report();
        let on = settings(true);
        let mut with_updates = facts(&report, &on);
        with_updates.updates_bytes = 2_400_000_000;
        let found = insights(&with_updates);
        assert_eq!(found.first().unwrap().kind, InsightKind::UpdatesUsedALot);
        assert!(found.first().unwrap().body.contains("2.4 GB of updates"));

        with_updates.updates_bytes = 999_999_999;
        assert_eq!(kinds(&with_updates), []);
    }

    #[test]
    fn tips_that_spiderred_watched_only_part_of_the_week() {
        let mut report = quiet_report();
        report.this_week = week(86_400 + 3 * 3_600, 0, 0, 0);
        let found = insights(&facts(&report, &settings(true)));
        assert_eq!(found.first().unwrap().kind, InsightKind::PartlyWatched);
        assert_eq!(found.first().unwrap().tone, InsightTone::Tip);
        assert!(
            found
                .first()
                .unwrap()
                .body
                .contains("1 day 3 hours of the last 7 days")
        );

        // A week that was not watched at all is the empty state of the card, not a tip.
        report.this_week = week(0, 0, 0, 0);
        assert_eq!(kinds(&facts(&report, &settings(true))), []);
        report.this_week = week(2 * 86_400, 0, 0, 0);
        assert_eq!(kinds(&facts(&report, &settings(true))), []);
    }

    #[test]
    fn tips_that_the_helper_is_needed_to_count_programs() {
        let report = quiet_report();
        let on = settings(true);
        let mut without = facts(&report, &on);
        without.traffic_available = false;
        let found = insights(&without);
        assert_eq!(
            found.first().unwrap().kind,
            InsightKind::PerProgramUnavailable
        );
        assert_eq!(
            found.first().unwrap().action.as_ref().map(|a| a.page),
            Some(InsightPage::Help)
        );
    }

    #[test]
    fn tips_to_name_devices_only_while_search_is_on() {
        let report = quiet_report();
        let mut unnamed = device("Unnamed device", "2026-10-01T00:00:00Z");
        unnamed.id = 2;
        let mut named_by_user = device("Kitchen", "2026-10-01T00:00:00Z");
        named_by_user.user_name = Some("Kitchen".to_owned());
        let mut named_by_itself = device("TV", "2026-10-01T00:00:00Z");
        named_by_itself.discovered_name = Some("TV".to_owned());
        let mut router = device("Your router", "2026-10-01T00:00:00Z");
        router.is_router = true;
        let devices = [unnamed, named_by_user, named_by_itself, router];

        let on = settings(true);
        let mut with_devices = facts(&report, &on);
        with_devices.devices = &devices;
        let found = insights(&with_devices);
        assert_eq!(found.first().unwrap().kind, InsightKind::UnnamedDevices);
        assert_eq!(found.first().unwrap().title, "1 device without a name");

        let off = settings(false);
        let mut with_search_off = facts(&report, &off);
        with_search_off.devices = &devices;
        assert_eq!(kinds(&with_search_off), [InsightKind::SearchOff]);
    }

    #[test]
    fn tips_to_turn_on_search_while_it_is_off() {
        let report = quiet_report();
        let off = settings(false);
        let found = insights(&facts(&report, &off));
        assert_eq!(found.len(), 1);
        let tip = found.first().unwrap();
        assert_eq!(tip.kind, InsightKind::SearchOff);
        assert_eq!(
            tip.action.as_ref().map(|a| a.page),
            Some(InsightPage::Settings)
        );
    }

    /// Everything that can fire does.
    fn loud_report() -> WeekReport {
        let mut report = quiet_report();
        report.this_week = week(86_400, 9_000_000_000, 7_000_000_000, 3_600);
        report.week_before = Some(week(WEEK, 4_000_000_000, 0, WEEK));
        report.comparison = WeekComparison::Compared { percent: 300 };
        report.top_programs = vec![named("hellotool", 13_000_000_000)];
        report.new_devices = vec!["Pixel 7".to_owned()];
        report.new_device_count = 1;
        report
    }

    #[test]
    fn shows_news_before_tips_and_never_more_than_five() {
        let report = loud_report();
        let off = settings(false);
        let mut everything = facts(&report, &off);
        everything.updates_bytes = 3_000_000_000;
        everything.traffic_available = false;

        let found = insights(&everything);
        assert_eq!(found.len(), MAX_INSIGHTS);
        assert_eq!(
            found.iter().map(|item| item.kind).collect::<Vec<_>>(),
            [
                InsightKind::NewDevices,
                InsightKind::MoreDataThanUsual,
                InsightKind::OneProgramUsedMost,
                InsightKind::ManyUploads,
                InsightKind::UpdatesUsedALot,
            ],
            "the tips make way for the news"
        );

        // With less news, the tips fill the room, news still first.
        let mut calmer = loud_report();
        calmer.new_device_count = 0;
        calmer.new_devices.clear();
        calmer.comparison = WeekComparison::NotKept;
        calmer.top_programs.clear();
        calmer.this_week = week(86_400, 1_000, 0, 3_600);
        let found = insights(&facts(&calmer, &off));
        assert_eq!(
            found.iter().map(|item| item.kind).collect::<Vec<_>>(),
            [InsightKind::PartlyWatched, InsightKind::SearchOff]
        );
    }

    #[test]
    fn writes_every_insight_in_plain_calm_words() {
        let off = settings(false);
        let mut all = Vec::new();
        for traffic_available in [true, false] {
            let report = loud_report();
            let mut everything = facts(&report, &off);
            everything.updates_bytes = 3_000_000_000;
            everything.traffic_available = traffic_available;
            all.extend(insights(&everything));
        }
        let mut calmer = loud_report();
        calmer.new_device_count = 0;
        calmer.comparison = WeekComparison::Compared { percent: -75 };
        calmer.this_week = week(86_400, 1_000_000_000, 0, 3_600);
        calmer.week_before = Some(week(WEEK, 4_000_000_000, 0, WEEK));
        calmer.top_programs.clear();
        all.extend(insights(&facts(&calmer, &off)));
        let mut helper_missing = facts(&calmer, &off);
        helper_missing.traffic_available = false;
        all.extend(insights(&helper_missing));
        let on = settings(true);
        let unnamed = [device("Unnamed device", "2026-10-01T00:00:00Z")];
        let mut with_unnamed = facts(&calmer, &on);
        with_unnamed.devices = &unnamed;
        all.extend(insights(&with_unnamed));

        let seen: std::collections::HashSet<InsightKind> =
            all.iter().map(|item| item.kind).collect();
        assert_eq!(seen.len(), 10, "every kind was written: {seen:?}");
        for item in &all {
            let text = format!("{} {}", item.title, item.body).to_lowercase();
            for word in FEAR_WORDS {
                assert!(!text.contains(word), "{word} in {item:?}");
            }
            assert!(item.title.chars().count() <= 60, "{item:?}");
            assert!(!item.title.ends_with('.'), "{item:?}");
            assert!(item.body.ends_with('.'), "{item:?}");
            assert!(item.body.chars().count() <= 220, "{item:?}");
            assert!(item.body.matches(". ").count() < 3, "{item:?}");
            if let Some(action) = &item.action {
                assert!(action.label.chars().count() <= 30, "{item:?}");
            }
        }
    }

    // The weekly summary

    fn busy_report() -> WeekReport {
        let mut report = quiet_report();
        report.this_week = week(WEEK, 5_000_000_000, 200_000_000, WEEK);
        report.week_before = Some(week(WEEK, 3_700_000_000, 0, WEEK));
        report.comparison = WeekComparison::Compared { percent: 41 };
        report
    }

    #[test]
    fn digest_sums_the_week_up_and_compares_it() {
        let text = digest_text(&busy_report()).expect("a watched week has a summary");
        assert_eq!(text.title, "Your week on the network");
        assert_eq!(
            text.body,
            "This PC used 5.2 GB in the last 7 days, about 41% more than the week before. Open SpiderRed to see more."
        );
    }

    #[test]
    fn digest_says_about_the_same_when_the_week_did_not_change() {
        let mut report = busy_report();
        report.comparison = WeekComparison::Compared { percent: 0 };
        let text = digest_text(&report).expect("summary").body;
        assert!(
            text.contains("in the last 7 days, about the same as the week before."),
            "{text}"
        );
    }

    #[test]
    fn digest_names_new_devices_by_number_and_says_less_when_it_is_less() {
        let mut report = busy_report();
        report.comparison = WeekComparison::Compared { percent: -25 };
        report.new_devices = vec!["Pixel 7".to_owned()];
        report.new_device_count = 1;
        let one = digest_text(&report).expect("summary").body;
        assert!(
            one.contains("about 25% less than the week before."),
            "{one}"
        );
        assert!(one.contains(" 1 new device joined. "), "{one}");

        report.new_device_count = 3;
        let three = digest_text(&report).expect("summary").body;
        assert!(three.contains(" 3 new devices joined. "), "{three}");
    }

    #[test]
    fn digest_does_not_compare_when_there_is_nothing_to_compare_with() {
        let mut report = busy_report();
        report.comparison = WeekComparison::NotKept;
        let body = digest_text(&report).expect("summary").body;
        assert_eq!(
            body,
            "This PC used 5.2 GB in the last 7 days. Open SpiderRed to see more."
        );
    }

    #[test]
    fn digest_does_not_claim_a_number_for_a_pc_that_was_not_measured() {
        let mut report = busy_report();
        report.this_week.this_pc = UsageTotals::default();
        let body = digest_text(&report).expect("summary").body;
        assert_eq!(
            body,
            "SpiderRed watched your network for 7 days of the last 7 days. Open SpiderRed to see more."
        );
    }

    #[test]
    fn digest_is_quiet_for_a_week_that_was_watched_less_than_a_day() {
        let mut report = busy_report();
        report.this_week.watched_seconds = 86_399;
        assert_eq!(digest_text(&report), None);
        report.this_week.watched_seconds = 0;
        assert_eq!(digest_text(&report), None);
        report.this_week.watched_seconds = 86_400;
        assert!(digest_text(&report).is_some());
    }

    #[test]
    fn digest_is_short_and_free_of_fear_words_even_for_huge_numbers() {
        let mut report = busy_report();
        report.this_week.this_pc.received_bytes = u64::MAX / 2;
        report.comparison = WeekComparison::Compared { percent: i32::MAX };
        report.new_device_count = u32::MAX;
        let text = digest_text(&report).expect("summary");
        assert!(text.body.chars().count() <= 200, "{}", text.body);
        let all = format!("{} {}", text.title, text.body).to_lowercase();
        for word in FEAR_WORDS {
            assert!(!all.contains(word), "{word} in {all}");
        }
    }
}
