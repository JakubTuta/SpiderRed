//! How good the connection is, from echo requests to the router and to the name server this PC
//! uses (ADR-041). Pure: the caller sends the requests and keeps the clock.

use std::collections::{HashMap, VecDeque};
use std::net::Ipv4Addr;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::api::{HistoryResolution, LinkQuality, QualityBucket, QualityLevel, QualityPoint};
use crate::history::bucket_start;

/// How many requests the live window holds: ten minutes at one request every five seconds.
pub const WINDOW_REQUESTS: usize = 120;

/// Fewer requests than this say nothing yet.
const MIN_REQUESTS: usize = 6;

/// Where an echo request goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Target {
    /// The router: the way inside the home.
    Home,
    /// The name server this PC uses on the internet: the way out.
    Internet,
}

impl Target {
    /// The name used in the database.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Internet => "internet",
        }
    }

    /// The target a database name stands for.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "home" => Some(Self::Home),
            "internet" => Some(Self::Internet),
            _ => None,
        }
    }
}

/// The last requests to one address. `None` is a request that got no answer.
#[derive(Debug, Default)]
pub struct Window {
    requests: VecDeque<Option<u32>>,
    /// Some request got an answer since the window was last cleared. An address that never
    /// answers ignores echo requests; that says nothing about the connection.
    answered_ever: bool,
}

impl Window {
    /// An empty window.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the result of one request, and forgets the oldest when the window is full.
    pub fn push(&mut self, answer: Option<Duration>) {
        if self.requests.len() == WINDOW_REQUESTS {
            self.requests.pop_front();
        }
        self.answered_ever |= answer.is_some();
        self.requests
            .push_back(answer.map(|time| u32::try_from(time.as_micros()).unwrap_or(u32::MAX)));
    }

    /// Forgets everything, for when the check is switched off or the address changes.
    pub fn clear(&mut self) {
        self.requests.clear();
        self.answered_ever = false;
    }

    /// What the window shows about `address`, or `None` when it holds nothing.
    pub fn link(&self, target: Target, address: Ipv4Addr) -> Option<LinkQuality> {
        if self.requests.is_empty() {
            return None;
        }
        let answered: Vec<u32> = self.requests.iter().flatten().copied().collect();
        let samples = self.requests.len();
        let lost = samples - answered.len();
        let loss_percent = percent(lost, samples);
        let slowest = percentile_95(&answered);
        Some(LinkQuality {
            address: address.to_string(),
            level: (samples >= MIN_REQUESTS && self.answered_ever)
                .then(|| level(target, loss_percent, slowest)),
            silent: !self.answered_ever && samples >= MIN_REQUESTS,
            samples: u32::try_from(samples).unwrap_or(u32::MAX),
            loss_percent,
            average_ms: average_us(&answered).map(ms),
            slowest_ms: slowest.map(|us| ms(f64::from(us))),
            jitter_ms: jitter_us(self.requests.iter().flatten().copied()).map(ms),
            recent_ms: self
                .requests
                .iter()
                .map(|answer| answer.map(|us| ms(f64::from(us))))
                .collect(),
        })
    }
}

fn percent(part: usize, whole: usize) -> f64 {
    if whole == 0 {
        return 0.0;
    }
    // Counts here are at most a few thousand, far inside what `f64` holds exactly.
    #[allow(clippy::cast_precision_loss, reason = "small counts")]
    let ratio = part as f64 / whole as f64;
    ratio * 100.0
}

fn ms(microseconds: f64) -> f64 {
    microseconds / 1000.0
}

fn average_us(answered: &[u32]) -> Option<f64> {
    if answered.is_empty() {
        return None;
    }
    let sum: u64 = answered.iter().map(|&time| u64::from(time)).sum();
    #[allow(
        clippy::cast_precision_loss,
        reason = "a sum of at most a few thousand times"
    )]
    Some(sum as f64 / answered.len() as f64)
}

/// The time that 19 of 20 answers beat, in microseconds.
fn percentile_95(answered: &[u32]) -> Option<u32> {
    let mut sorted = answered.to_vec();
    sorted.sort_unstable();
    let rank = (sorted.len() * 95).div_ceil(100).max(1);
    sorted.get(rank - 1).copied()
}

/// The mean change from one answer to the next, in microseconds.
fn jitter_us(answered: impl Iterator<Item = u32>) -> Option<f64> {
    let mut previous = None;
    let (mut sum, mut pairs) = (0_u64, 0_u32);
    for time in answered {
        if let Some(before) = previous {
            sum += u64::from(time.abs_diff(before));
            pairs += 1;
        }
        previous = Some(time);
    }
    (pairs > 0).then(|| {
        #[allow(
            clippy::cast_precision_loss,
            reason = "a sum of at most a few thousand times"
        )]
        let total = sum as f64;
        total / f64::from(pairs)
    })
}

/// Lost requests above these shares make a link poor or bad.
const POOR_LOSS_PERCENT: f64 = 2.0;
const BAD_LOSS_PERCENT: f64 = 10.0;

/// The slowest-answer limits in microseconds: (poor above, bad above).
const HOME_SLOW_US: (u32, u32) = (40_000, 100_000);
const INTERNET_SLOW_US: (u32, u32) = (120_000, 400_000);

fn level(target: Target, loss_percent: f64, slowest_us: Option<u32>) -> QualityLevel {
    let (poor, bad) = match target {
        Target::Home => HOME_SLOW_US,
        Target::Internet => INTERNET_SLOW_US,
    };
    let slowest = slowest_us.unwrap_or(0);
    if loss_percent >= BAD_LOSS_PERCENT || slowest > bad {
        QualityLevel::Bad
    } else if loss_percent >= POOR_LOSS_PERCENT || slowest > poor {
        QualityLevel::Poor
    } else {
        QualityLevel::Good
    }
}

/// What the two links mean for the person, in plain words.
pub fn summary(home: Option<&LinkQuality>, internet: Option<&LinkQuality>) -> String {
    if home.is_some_and(|link| link.silent) {
        return "Your router does not answer echo requests, so SpiderRed cannot judge your home network."
            .to_owned();
    }
    let Some(home_level) = home.and_then(|link| link.level) else {
        return "Checking your connection…".to_owned();
    };
    let text = match (home_level, internet) {
        (QualityLevel::Bad, _) => {
            "Your home network is having trouble. Data between this PC and your router is slow or getting lost. Try moving closer to the router, or use a cable."
        }
        (QualityLevel::Poor, _) => {
            "Your home network is a bit slow. Moving closer to the router, or using a cable, may help."
        }
        (QualityLevel::Good, None) => {
            "Your home network is working well. SpiderRed cannot check the internet itself, because this PC asks your router for names."
        }
        (QualityLevel::Good, Some(link)) if link.silent => {
            "Your home network is working well. Your name server does not answer echo requests, so SpiderRed cannot check the internet."
        }
        (QualityLevel::Good, Some(link)) => match link.level {
            None => "Your home network is working well. Checking the internet…",
            Some(QualityLevel::Good) => {
                "Your home network and your internet are both working well."
            }
            Some(_) => {
                "Your home network is fine. The slowness is beyond your router, so your internet provider may be the cause."
            }
        },
    };
    text.to_owned()
}

/// Requests, losses and times of one target in one bucket. Numbers are added together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Totals {
    /// Requests sent.
    pub requests: u64,
    /// Requests that got no answer.
    pub lost: u64,
    /// The times of the answers added up, in microseconds.
    pub time_sum_us: u64,
    /// The slowest answer, in microseconds.
    pub slowest_us: u64,
}

impl Totals {
    /// Counts one request.
    pub fn record(&mut self, answer: Option<Duration>) {
        self.requests += 1;
        match answer {
            None => self.lost += 1,
            Some(time) => {
                let us = u64::try_from(time.as_micros()).unwrap_or(u64::MAX);
                self.time_sum_us = self.time_sum_us.saturating_add(us);
                self.slowest_us = self.slowest_us.max(us);
            }
        }
    }

    /// Adds what `other` counted.
    pub fn add(&mut self, other: Self) {
        self.requests = self.requests.saturating_add(other.requests);
        self.lost = self.lost.saturating_add(other.lost);
        self.time_sum_us = self.time_sum_us.saturating_add(other.time_sum_us);
        self.slowest_us = self.slowest_us.max(other.slowest_us);
    }

    /// Nothing was counted.
    pub const fn is_empty(&self) -> bool {
        self.requests == 0
    }
}

/// One row of `quality_history`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// How long the bucket is.
    pub resolution: HistoryResolution,
    /// When the bucket starts, in Unix milliseconds.
    pub bucket_ms: i64,
    /// Where the requests went.
    pub target: Target,
    /// What was counted.
    pub totals: Totals,
}

/// The same numbers as a minute, an hour and a day row. `minute` is the start of the minute that
/// the requests were sent in.
pub fn rows(minute: Timestamp, target: Target, totals: Totals, zone: &TimeZone) -> [Row; 3] {
    [
        HistoryResolution::Minute,
        HistoryResolution::Hour,
        HistoryResolution::Day,
    ]
    .map(|resolution| Row {
        resolution,
        bucket_ms: bucket_start(resolution, minute, zone).as_millisecond(),
        target,
        totals,
    })
}

/// One bucket per start, filled from `rows` (all of one resolution).
pub fn buckets(starts: &[Timestamp], rows: &[Row]) -> Vec<QualityBucket> {
    let mut sums: HashMap<(i64, Target), Totals> = HashMap::new();
    for row in rows {
        sums.entry((row.bucket_ms, row.target))
            .or_default()
            .add(row.totals);
    }
    let point = |start: &Timestamp, target: Target| {
        let totals = sums.get(&(start.as_millisecond(), target))?;
        (!totals.is_empty()).then(|| point_of(*totals))
    };
    starts
        .iter()
        .map(|start| QualityBucket {
            start: *start,
            home: point(start, Target::Home),
            internet: point(start, Target::Internet),
        })
        .collect()
}

fn point_of(totals: Totals) -> QualityPoint {
    let answered = totals.requests - totals.lost.min(totals.requests);
    QualityPoint {
        samples: u32::try_from(totals.requests).unwrap_or(u32::MAX),
        loss_percent: percent(
            usize::try_from(totals.lost).unwrap_or(usize::MAX),
            usize::try_from(totals.requests).unwrap_or(usize::MAX),
        ),
        average_ms: (answered > 0).then(|| {
            #[allow(
                clippy::cast_precision_loss,
                reason = "sums of microseconds stay far below 2^52"
            )]
            let average = totals.time_sum_us as f64 / answered as f64;
            ms(average)
        }),
        slowest_ms: (answered > 0).then(|| {
            #[allow(
                clippy::cast_precision_loss,
                reason = "microseconds stay far below 2^52"
            )]
            let slowest = totals.slowest_us as f64;
            ms(slowest)
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADDRESS: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 1);

    fn window(answers: &[Option<u64>]) -> Window {
        let mut window = Window::new();
        for answer in answers {
            window.push(answer.map(Duration::from_millis));
        }
        window
    }

    fn all(count: usize, answer: Option<u64>) -> Vec<Option<u64>> {
        vec![answer; count]
    }

    #[test]
    fn does_say_nothing_for_an_empty_window() {
        assert!(Window::new().link(Target::Home, ADDRESS).is_none());
    }

    #[test]
    fn does_not_give_a_level_before_enough_requests() {
        let link = window(&all(5, Some(2)))
            .link(Target::Home, ADDRESS)
            .unwrap();

        assert_eq!(link.level, None);
        assert_eq!(link.samples, 5);
    }

    #[test]
    fn does_call_a_fast_link_without_loss_good() {
        let link = window(&all(20, Some(3)))
            .link(Target::Home, ADDRESS)
            .unwrap();

        assert_eq!(link.level, Some(QualityLevel::Good));
        assert!(link.loss_percent.abs() < 1e-9);
        assert_eq!(link.average_ms, Some(3.0));
        assert_eq!(link.jitter_ms, Some(0.0));
    }

    #[test]
    fn does_count_lost_requests_as_a_share() {
        let mut answers = all(18, Some(3));
        answers.extend(all(2, None));

        let link = window(&answers).link(Target::Internet, ADDRESS).unwrap();

        assert!((link.loss_percent - 10.0).abs() < 1e-9);
        assert_eq!(link.level, Some(QualityLevel::Bad));
        assert_eq!(link.average_ms, Some(3.0));
    }

    #[test]
    fn does_call_two_lost_in_a_hundred_poor() {
        let mut answers = all(98, Some(3));
        answers.extend(all(2, None));

        let link = window(&answers).link(Target::Home, ADDRESS).unwrap();

        assert_eq!(link.level, Some(QualityLevel::Poor));
    }

    #[test]
    fn does_judge_the_internet_by_longer_times_than_the_home() {
        let slow = all(20, Some(150));

        let home = window(&slow).link(Target::Home, ADDRESS).unwrap();
        let internet = window(&slow).link(Target::Internet, ADDRESS).unwrap();

        assert_eq!(home.level, Some(QualityLevel::Bad));
        assert_eq!(internet.level, Some(QualityLevel::Poor));
    }

    #[test]
    fn does_not_let_one_slow_answer_spoil_a_good_link() {
        let mut answers = all(99, Some(3));
        answers.push(Some(500));

        let link = window(&answers).link(Target::Home, ADDRESS).unwrap();

        assert_eq!(link.level, Some(QualityLevel::Good));
        assert_eq!(link.slowest_ms, Some(3.0));
    }

    #[test]
    fn does_measure_jitter_between_answers() {
        let link = window(&[Some(10), Some(20), Some(10), Some(20), Some(10), Some(20)])
            .link(Target::Home, ADDRESS)
            .unwrap();

        assert_eq!(link.jitter_ms, Some(10.0));
    }

    #[test]
    fn does_keep_only_the_last_window_of_requests() {
        let mut answers = all(WINDOW_REQUESTS, None);
        answers.extend(all(WINDOW_REQUESTS, Some(2)));

        let link = window(&answers).link(Target::Home, ADDRESS).unwrap();

        assert_eq!(usize::try_from(link.samples).unwrap(), WINDOW_REQUESTS);
        assert!(link.loss_percent.abs() < 1e-9);
    }

    #[test]
    fn does_list_each_request_with_lost_ones_empty() {
        let link = window(&[Some(2), None, Some(4)])
            .link(Target::Home, ADDRESS)
            .unwrap();

        assert_eq!(link.recent_ms, vec![Some(2.0), None, Some(4.0)]);
    }

    #[test]
    fn does_report_no_average_when_nothing_answered_for_a_while() {
        let mut answers = all(1, Some(2));
        answers.extend(all(WINDOW_REQUESTS, None));

        let link = window(&answers).link(Target::Home, ADDRESS).unwrap();

        assert_eq!(link.average_ms, None);
        assert_eq!(link.slowest_ms, None);
        assert_eq!(link.level, Some(QualityLevel::Bad));
        assert!(
            !link.silent,
            "it answered once, so it was not ignoring requests"
        );
    }

    #[test]
    fn does_call_an_address_that_never_answers_silent_and_not_bad() {
        let link = window(&all(10, None))
            .link(Target::Internet, ADDRESS)
            .unwrap();

        assert!(link.silent);
        assert_eq!(link.level, None);
        assert!((link.loss_percent - 100.0).abs() < 1e-9);
    }

    #[test]
    fn does_not_call_an_address_silent_before_enough_requests() {
        let link = window(&all(3, None))
            .link(Target::Internet, ADDRESS)
            .unwrap();

        assert!(!link.silent);
    }

    #[test]
    fn does_forget_that_an_address_answered_when_cleared() {
        let mut window = window(&all(10, Some(2)));
        window.clear();
        for _ in 0..10 {
            window.push(None);
        }

        assert!(window.link(Target::Home, ADDRESS).unwrap().silent);
    }

    #[test]
    fn does_forget_everything_on_clear() {
        let mut window = window(&all(10, Some(2)));
        window.clear();

        assert!(window.link(Target::Home, ADDRESS).is_none());
    }

    fn link(level: Option<QualityLevel>) -> LinkQuality {
        LinkQuality {
            address: "1.1.1.1".to_owned(),
            level,
            silent: false,
            samples: 20,
            loss_percent: 0.0,
            average_ms: Some(5.0),
            slowest_ms: Some(6.0),
            jitter_ms: Some(1.0),
            recent_ms: Vec::new(),
        }
    }

    #[test]
    fn does_say_it_is_checking_before_the_home_link_has_a_level() {
        assert_eq!(summary(None, None), "Checking your connection…");
        assert_eq!(
            summary(Some(&link(None)), None),
            "Checking your connection…"
        );
    }

    #[test]
    fn does_blame_the_home_network_first() {
        let bad = link(Some(QualityLevel::Bad));
        let fine = link(Some(QualityLevel::Good));

        assert!(
            summary(Some(&bad), Some(&fine)).starts_with("Your home network is having trouble.")
        );
        let poor = link(Some(QualityLevel::Poor));
        assert!(summary(Some(&poor), Some(&bad)).starts_with("Your home network is a bit slow."));
    }

    #[test]
    fn does_point_at_the_provider_when_only_the_internet_is_slow() {
        let fine = link(Some(QualityLevel::Good));
        let slow = link(Some(QualityLevel::Poor));

        assert!(summary(Some(&fine), Some(&slow)).contains("internet provider"));
    }

    #[test]
    fn does_not_blame_anyone_when_an_address_ignores_echo_requests() {
        let fine = link(Some(QualityLevel::Good));
        let silent = LinkQuality {
            silent: true,
            ..link(None)
        };

        assert!(summary(Some(&silent), Some(&fine)).contains("router does not answer"));
        assert!(
            summary(Some(&fine), Some(&silent))
                .contains("name server does not answer echo requests")
        );
    }

    #[test]
    fn does_say_all_is_well_when_both_links_are_good() {
        let fine = link(Some(QualityLevel::Good));

        assert_eq!(
            summary(Some(&fine), Some(&fine)),
            "Your home network and your internet are both working well."
        );
    }

    #[test]
    fn does_say_why_the_internet_is_not_checked_when_names_come_from_the_router() {
        let fine = link(Some(QualityLevel::Good));

        assert!(summary(Some(&fine), None).contains("asks your router for names"));
    }

    #[test]
    fn does_keep_going_while_the_internet_link_has_too_few_requests() {
        let fine = link(Some(QualityLevel::Good));

        assert!(summary(Some(&fine), Some(&link(None))).ends_with("Checking the internet…"));
    }

    #[test]
    fn does_add_totals_and_keep_the_slowest() {
        let mut first = Totals::default();
        first.record(Some(Duration::from_millis(4)));
        first.record(None);
        let mut second = Totals::default();
        second.record(Some(Duration::from_millis(9)));

        first.add(second);

        assert_eq!(first.requests, 3);
        assert_eq!(first.lost, 1);
        assert_eq!(first.time_sum_us, 13_000);
        assert_eq!(first.slowest_us, 9_000);
    }

    #[test]
    fn does_make_a_row_for_each_resolution_in_the_zone() {
        let minute: Timestamp = "2026-12-10T10:07:00Z".parse().unwrap();
        let mut totals = Totals::default();
        totals.record(Some(Duration::from_millis(2)));

        let made = rows(minute, Target::Home, totals, &TimeZone::UTC);

        let starts: Vec<_> = made.iter().map(|row| row.bucket_ms).collect();
        assert_eq!(
            starts,
            vec![
                "2026-12-10T10:07:00Z"
                    .parse::<Timestamp>()
                    .unwrap()
                    .as_millisecond(),
                "2026-12-10T10:00:00Z"
                    .parse::<Timestamp>()
                    .unwrap()
                    .as_millisecond(),
                "2026-12-10T00:00:00Z"
                    .parse::<Timestamp>()
                    .unwrap()
                    .as_millisecond(),
            ]
        );
        assert!(made.iter().all(|row| row.totals == totals));
    }

    #[test]
    fn does_fill_buckets_and_leave_unasked_ones_empty() {
        let first: Timestamp = "2026-12-10T10:00:00Z".parse().unwrap();
        let second: Timestamp = "2026-12-10T10:01:00Z".parse().unwrap();
        let mut home = Totals::default();
        home.record(Some(Duration::from_millis(4)));
        home.record(None);
        let rows = [Row {
            resolution: HistoryResolution::Minute,
            bucket_ms: first.as_millisecond(),
            target: Target::Home,
            totals: home,
        }];

        let made = buckets(&[first, second], &rows);

        let point = made[0].home.unwrap();
        assert_eq!(point.samples, 2);
        assert!((point.loss_percent - 50.0).abs() < 1e-9);
        assert_eq!(point.average_ms, Some(4.0));
        assert!(made[0].internet.is_none());
        assert!(made[1].home.is_none());
    }

    #[test]
    fn does_name_targets_for_the_database_and_back() {
        for target in [Target::Home, Target::Internet] {
            assert_eq!(Target::parse(target.as_str()), Some(target));
        }
        assert_eq!(Target::parse("other"), None);
    }
}
