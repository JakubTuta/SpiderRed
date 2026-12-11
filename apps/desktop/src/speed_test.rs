//! The speed test, on a click (ADR-042).
//!
//! Only this app makes the calls, to Cloudflare's public test servers, and only when the person
//! presses **Test my speed**. Nothing about the person is sent: a few requests for zeros and
//! some zeros back. The result goes to the backend, which keeps it with the history.

use std::error::Error as _;
use std::future::Future;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use jiff::Timestamp;
use reqwest::Method;
use spiderred_core::api::{NewSpeedTest, SpeedTestStatus, SpeedTestStep};
use spiderred_core::speed_test::{
    DIRECTION_CAP_BYTES, FIRST_STEP_BYTES, best_mbps, clean_place, mbps, median, next_step_bytes,
    result,
};
use tauri::{AppHandle, Manager};

use crate::backend::Backend;
use crate::connect;

/// The test servers.
const ORIGIN: &str = "https://speed.cloudflare.com";

/// In a debug build, the address of a fake test server to ask instead of Cloudflare.
const DEBUG_ENDPOINT_VARIABLE: &str = "SPIDERRED_SPEED_ENDPOINT";

/// How long one request may take.
const REQUEST_WITHIN: Duration = Duration::from_secs(15);

/// How long to wait before a request that got no answer is asked once more.
const RETRY_AFTER: Duration = Duration::from_millis(500);

/// How long the backend gets to take the result.
const SAVE_WITHIN: Duration = Duration::from_secs(5);

/// How many round trips are timed, after one that opens the connection and is not counted.
const LATENCY_ROUNDS: usize = 10;

/// A direction stops asking for more when the steps so far took this long together.
const DIRECTION_BUDGET: Duration = Duration::from_secs(7);

/// A direction takes at most this many steps.
const MOST_STEPS: usize = 8;

/// What the person sees when the servers refuse.
const UNAVAILABLE: &str = "The speed test is not available right now. Please try again later.";

/// What the person sees when the servers cannot be reached.
const OFFLINE: &str =
    "The speed test could not reach the internet. Check your connection and try again.";

/// Why a test did not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    /// The servers answered with a refusal or with something that is not a test file. It is not
    /// asked again by itself: a server that said no gets no more requests.
    Unavailable,
    /// There was no answer.
    Offline,
}

impl Failure {
    const fn message(self) -> &'static str {
        match self {
            Self::Unavailable => UNAVAILABLE,
            Self::Offline => OFFLINE,
        }
    }
}

/// One timed round trip.
struct Probe {
    took: Duration,
    /// The place of the server, when it said.
    place: Option<String>,
}

/// Where the test moves its data. Tests replace it.
trait SpeedProvider {
    /// One round trip that moves no data.
    async fn latency(&self) -> Result<Probe, Failure>;
    /// How long it took to receive `bytes`.
    async fn download(&self, bytes: u64) -> Result<Duration, Failure>;
    /// How long it took to send `bytes`.
    async fn upload(&self, bytes: u64) -> Result<Duration, Failure>;
}

/// Cloudflare's measurement endpoints. They need no account and no token for requests this small.
struct Cloudflare {
    client: reqwest::Client,
    origin: String,
}

impl Cloudflare {
    fn new(origin: String) -> Option<Self> {
        let mut builder = reqwest::Client::builder()
            .timeout(REQUEST_WITHIN)
            // A redirect is an answer that is not a test file.
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("SpiderRed");
        if origin != ORIGIN {
            // A fake server on this PC is reached directly, whatever the PC's proxy says.
            builder = builder.no_proxy();
        }
        let client = builder
            .build()
            .inspect_err(|error| tracing::warn!(%error, "could not make a speed test client"))
            .ok()?;
        Some(Self { client, origin })
    }
}

/// A request that got an answer: a refusal is not a lost connection.
fn accepted(response: &reqwest::Response) -> Result<(), Failure> {
    if response.status().is_success() {
        Ok(())
    } else {
        tracing::warn!(status = %response.status(), "the speed test server said no");
        Err(Failure::Unavailable)
    }
}

/// How long the server says it spent on the request. The delay is the time on the wire, so
/// this is taken off. `server-timing` lists named parts such as `cfSpeedEdge;dur=5`; only the
/// parts that are time spent at Cloudflare count, and a part with a nonsense time counts for
/// nothing. Without the header nothing is taken off, and the delay is a little too long.
fn server_time(headers: &reqwest::header::HeaderMap) -> Duration {
    let values = headers
        .get_all("server-timing")
        .iter()
        .filter_map(|value| value.to_str().ok());
    server_time_in(values)
}

fn server_time_in<'a>(values: impl Iterator<Item = &'a str>) -> Duration {
    /// The parts of `server-timing` that are time spent at the server, not on the way.
    const SERVER_PARTS: [&str; 2] = ["cfSpeedEdge", "cfSpeedWorker"];
    let mut total_ms = 0.0;
    for entry in values.flat_map(|value| value.split(',')) {
        let mut parts = entry.split(';').map(str::trim);
        if !parts
            .next()
            .is_some_and(|name| SERVER_PARTS.contains(&name))
        {
            continue;
        }
        let milliseconds = parts
            .find_map(|part| part.strip_prefix("dur="))
            .and_then(|digits| digits.parse::<f64>().ok())
            .filter(|ms| ms.is_finite() && (0.0..=10_000.0).contains(ms));
        total_ms += milliseconds.unwrap_or(0.0);
    }
    Duration::from_secs_f64(total_ms / 1000.0)
}

/// Where the server is, from the short code of its data centre. Downloads name it `colo` and
/// uploads `cf-meta-colo`. The same answer also carries the person's address and city, which
/// are never read.
fn place_of(headers: &reqwest::header::HeaderMap) -> Option<String> {
    ["colo", "cf-meta-colo"]
        .iter()
        .find_map(|name| headers.get(*name))
        .and_then(|value| value.to_str().ok())
        .and_then(clean_place)
}

fn unreachable(error: &reqwest::Error) -> Failure {
    // The cause is in the source of the error: "error sending request" alone says nothing.
    tracing::warn!(
        %error,
        cause = error.source().map(ToString::to_string),
        "the speed test server did not answer"
    );
    Failure::Offline
}

impl SpeedProvider for Cloudflare {
    async fn latency(&self) -> Result<Probe, Failure> {
        let started = Instant::now();
        let response = self
            .client
            .get(format!("{}/__down?bytes=0", self.origin))
            .send()
            .await
            .map_err(|e| unreachable(&e))?;
        accepted(&response)?;
        let place = place_of(response.headers());
        let server_time = server_time(response.headers());
        response.bytes().await.map_err(|e| unreachable(&e))?;
        Ok(Probe {
            took: started.elapsed().saturating_sub(server_time),
            place,
        })
    }

    async fn download(&self, bytes: u64) -> Result<Duration, Failure> {
        let started = Instant::now();
        let response = self
            .client
            .get(format!("{}/__down?bytes={bytes}", self.origin))
            .send()
            .await
            .map_err(|e| unreachable(&e))?;
        accepted(&response)?;
        let body = response.bytes().await.map_err(|e| unreachable(&e))?;
        let took = started.elapsed();
        if u64::try_from(body.len()) == Ok(bytes) {
            Ok(took)
        } else {
            tracing::warn!("the speed test server sent a different amount than asked for");
            Err(Failure::Unavailable)
        }
    }

    async fn upload(&self, bytes: u64) -> Result<Duration, Failure> {
        let Ok(length) = usize::try_from(bytes) else {
            return Err(Failure::Unavailable);
        };
        let body = vec![0_u8; length];
        let started = Instant::now();
        let response = self
            .client
            .post(format!("{}/__up", self.origin))
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .body(body)
            .send()
            .await
            .map_err(|e| unreachable(&e))?;
        accepted(&response)?;
        response.bytes().await.map_err(|e| unreachable(&e))?;
        Ok(started.elapsed())
    }
}

/// Runs the whole test and reports each measurement.
async fn measure(
    provider: &impl SpeedProvider,
    report: &impl Fn(SpeedTestStatus),
) -> Result<NewSpeedTest, Failure> {
    let running = |step, speed| SpeedTestStatus::Running { step, mbps: speed };

    report(running(SpeedTestStep::Latency, None));
    let (latency_ms, server) = latency(provider).await?;
    report(running(SpeedTestStep::Download, None));
    let download_mbps = ramp(provider, Direction::Download, |speed| {
        report(running(SpeedTestStep::Download, Some(speed)));
    })
    .await?;
    report(running(SpeedTestStep::Upload, None));
    let upload_mbps = ramp(provider, Direction::Upload, |speed| {
        report(running(SpeedTestStep::Upload, Some(speed)));
    })
    .await?;
    Ok(NewSpeedTest {
        download_mbps,
        upload_mbps,
        latency_ms,
        server,
    })
}

/// Asks again, once, when a request got no answer. The first request of a test also looks up the
/// name, finds the proxy and sets up the secure connection, and any of those can fail now and work
/// a moment later. A refusal is never asked again (ADR-042).
async fn again_if_lost<T, Fut>(mut ask: impl FnMut() -> Fut) -> Result<T, Failure>
where
    Fut: Future<Output = Result<T, Failure>>,
{
    match ask().await {
        Err(Failure::Offline) => {
            tokio::time::sleep(RETRY_AFTER).await;
            ask().await
        }
        other => other,
    }
}

/// The middle of several round trips, and where the server is. The first request opens the
/// connection, so it is not counted. A server that is not reachable on the first request, asked
/// twice, ends the test. After that, a lost request is skipped.
async fn latency(provider: &impl SpeedProvider) -> Result<(f64, Option<String>), Failure> {
    let mut place = again_if_lost(|| provider.latency()).await?.place;
    let mut times = Vec::with_capacity(LATENCY_ROUNDS);
    for _ in 0..LATENCY_ROUNDS {
        match provider.latency().await {
            Ok(probe) => {
                place = place.or(probe.place);
                times.push(probe.took.as_secs_f64() * 1000.0);
            }
            Err(Failure::Unavailable) => return Err(Failure::Unavailable),
            Err(Failure::Offline) => {}
        }
    }
    median(&times).map(|ms| (ms, place)).ok_or(Failure::Offline)
}

#[derive(Clone, Copy)]
enum Direction {
    Download,
    Upload,
}

/// Moves bigger and bigger steps of data until the steps have taken [`DIRECTION_BUDGET`] or the
/// cap of bytes is reached, and returns the speed. `progress` gets the speed of each step.
async fn ramp(
    provider: &impl SpeedProvider,
    direction: Direction,
    progress: impl Fn(f64),
) -> Result<f64, Failure> {
    let mut steps = Vec::new();
    let mut spent = Duration::ZERO;
    let mut moved = 0;
    let mut bytes = FIRST_STEP_BYTES;
    while steps.len() < MOST_STEPS && spent < DIRECTION_BUDGET {
        let took = match direction {
            Direction::Download => again_if_lost(|| provider.download(bytes)).await?,
            Direction::Upload => again_if_lost(|| provider.upload(bytes)).await?,
        };
        progress(mbps(bytes, took));
        steps.push((bytes, took));
        spent += took;
        moved += bytes;
        let next = next_step_bytes(bytes, took);
        if moved + next > DIRECTION_CAP_BYTES {
            break;
        }
        bytes = next;
    }
    best_mbps(&steps).ok_or(Failure::Unavailable)
}

/// Where the test stands. Kept in Tauri's managed state.
#[derive(Default)]
pub(crate) struct SpeedTests {
    status: Mutex<Option<SpeedTestStatus>>,
}

impl SpeedTests {
    fn lock(&self) -> MutexGuard<'_, Option<SpeedTestStatus>> {
        // A panic while holding the lock leaves plain data behind, so carry on.
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What to show the person.
    pub(crate) fn status(&self) -> SpeedTestStatus {
        self.lock().clone().unwrap_or(SpeedTestStatus::Idle)
    }

    /// Starts a test. `false` when one is already running.
    fn begin(&self) -> bool {
        let mut status = self.lock();
        if matches!(*status, Some(SpeedTestStatus::Running { .. })) {
            return false;
        }
        *status = Some(SpeedTestStatus::Running {
            step: SpeedTestStep::Latency,
            mbps: None,
        });
        true
    }

    fn set(&self, status: SpeedTestStatus) {
        *self.lock() = Some(status);
    }
}

/// Starts a test in the background. When one is running already, nothing starts. Returns what
/// the person should see now.
pub(crate) fn start(app: &AppHandle) -> SpeedTestStatus {
    let tests = app.state::<SpeedTests>();
    if !tests.begin() {
        return tests.status();
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let status = run(&app).await;
        app.state::<SpeedTests>().set(status);
    });
    tests.status()
}

/// Runs a test and keeps its result.
async fn run(app: &AppHandle) -> SpeedTestStatus {
    let Some(provider) = Cloudflare::new(origin()) else {
        return failed(Failure::Offline);
    };
    let tests = app.state::<SpeedTests>();
    match measure(&provider, &|status| tests.set(status)).await {
        Ok(test) => {
            save(app, &test).await;
            SpeedTestStatus::Done {
                result: result(Timestamp::now(), test),
            }
        }
        Err(failure) => failed(failure),
    }
}

fn failed(failure: Failure) -> SpeedTestStatus {
    SpeedTestStatus::Failed {
        message: failure.message().to_owned(),
    }
}

/// Where the test servers are: Cloudflare, or in a debug build the address in the variable.
fn origin() -> String {
    if cfg!(debug_assertions)
        && let Ok(address) = std::env::var(DEBUG_ENDPOINT_VARIABLE)
    {
        return address.trim_end_matches('/').to_owned();
    }
    ORIGIN.to_owned()
}

/// Gives the result to the backend. A backend that does not answer costs the person the entry in
/// the list of past tests, not the result on screen.
async fn save(app: &AppHandle, test: &NewSpeedTest) {
    let Ok(json) = serde_json::to_string(test) else {
        return;
    };
    let Ok(connection) = app.state::<Backend>().connection().await else {
        tracing::warn!("no backend to keep the speed test result");
        return;
    };
    let kept = connect::send(
        &connection,
        Method::POST,
        "/api/v1/speed-tests",
        &json,
        SAVE_WITHIN,
    )
    .await;
    if kept.is_none_or(|answer| answer.status != 201) {
        tracing::warn!("the backend did not keep the speed test result");
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::net::Ipv4Addr;
    use std::sync::Arc;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// One round trip of the fake: its time in milliseconds and the place the server names.
    type Round = Result<(u64, Option<&'static str>), Failure>;

    /// A provider whose speed is set by the test and whose round trips are listed in advance.
    struct Fake {
        latencies: Mutex<VecDeque<Round>>,
        download_mbps: f64,
        upload_mbps: f64,
        refuse_download: Option<Failure>,
        /// How many downloads fail with a lost connection before they work.
        lose_next_downloads: Mutex<u32>,
        downloaded: Mutex<Vec<u64>>,
        uploaded: Mutex<Vec<u64>>,
    }

    impl Fake {
        fn new(download_mbps: f64, upload_mbps: f64) -> Self {
            let mut latencies: VecDeque<_> = VecDeque::new();
            latencies.push_back(Ok((400, Some("WAW"))));
            for ms in [20, 12, 14, 16, 18, 10, 30, 22, 24, 26] {
                latencies.push_back(Ok((ms, None)));
            }
            Self {
                latencies: Mutex::new(latencies),
                download_mbps,
                upload_mbps,
                refuse_download: None,
                lose_next_downloads: Mutex::new(0),
                downloaded: Mutex::default(),
                uploaded: Mutex::default(),
            }
        }

        fn with_latencies(mut self, latencies: Vec<Round>) -> Self {
            self.latencies = Mutex::new(latencies.into());
            self
        }

        fn took(bytes: u64, mbps: f64) -> Duration {
            #[allow(clippy::cast_precision_loss, reason = "small test numbers")]
            Duration::from_secs_f64(bytes as f64 * 8.0 / (mbps * 1_000_000.0))
        }
    }

    #[allow(
        clippy::unused_async_trait_impl,
        reason = "a fake answers at once, without waiting for anything"
    )]
    impl SpeedProvider for Fake {
        async fn latency(&self) -> Result<Probe, Failure> {
            let next = self.latencies.lock().unwrap().pop_front();
            next.unwrap_or(Err(Failure::Offline))
                .map(|(ms, place)| Probe {
                    took: Duration::from_millis(ms),
                    place: place.map(str::to_owned),
                })
        }

        async fn download(&self, bytes: u64) -> Result<Duration, Failure> {
            if let Some(failure) = self.refuse_download {
                return Err(failure);
            }
            {
                let mut lost = self.lose_next_downloads.lock().unwrap();
                if *lost > 0 {
                    *lost -= 1;
                    return Err(Failure::Offline);
                }
            }
            self.downloaded.lock().unwrap().push(bytes);
            Ok(Self::took(bytes, self.download_mbps))
        }

        async fn upload(&self, bytes: u64) -> Result<Duration, Failure> {
            self.uploaded.lock().unwrap().push(bytes);
            Ok(Self::took(bytes, self.upload_mbps))
        }
    }

    fn near(left: f64, right: f64) -> bool {
        (left - right).abs() < 0.01
    }

    fn collect(reports: &Mutex<Vec<SpeedTestStatus>>) -> impl Fn(SpeedTestStatus) + '_ {
        |status| reports.lock().unwrap().push(status)
    }

    #[tokio::test]
    async fn measures_the_three_parts_and_reports_each_one() {
        let fake = Fake::new(100.0, 20.0);
        let reports = Mutex::new(Vec::new());

        let test = measure(&fake, &collect(&reports)).await.unwrap();

        assert!(near(test.download_mbps, 100.0), "{test:?}");
        assert!(near(test.upload_mbps, 20.0), "{test:?}");
        assert!(
            near(test.latency_ms, 19.0),
            "the median, not the warm-up: {test:?}"
        );
        assert_eq!(test.server.as_deref(), Some("WAW"));
        let steps: Vec<SpeedTestStep> = reports
            .lock()
            .unwrap()
            .iter()
            .filter_map(|status| match status {
                SpeedTestStatus::Running { step, .. } => Some(*step),
                _ => None,
            })
            .collect();
        assert_eq!(steps.first(), Some(&SpeedTestStep::Latency));
        assert_eq!(steps.last(), Some(&SpeedTestStep::Upload));
        assert!(steps.contains(&SpeedTestStep::Download));
        let speeds = reports.lock().unwrap().iter().any(|status| {
            matches!(status, SpeedTestStatus::Running { mbps: Some(speed), .. } if near(*speed, 100.0))
        });
        assert!(speeds, "the speed of a step is reported while it runs");
    }

    #[tokio::test]
    async fn starts_small_and_asks_for_more_while_the_link_keeps_up() {
        let fake = Fake::new(100.0, 100.0);

        measure(&fake, &|_| {}).await.unwrap();

        let asked = fake.downloaded.lock().unwrap().clone();
        assert_eq!(asked.first(), Some(&FIRST_STEP_BYTES));
        assert!(asked.windows(2).all(|pair| pair[1] >= pair[0]), "{asked:?}");
        assert!(
            asked.iter().any(|&bytes| bytes > FIRST_STEP_BYTES),
            "{asked:?}"
        );
    }

    #[tokio::test]
    async fn never_moves_more_than_the_cap_in_one_direction() {
        // So fast that no step is ever long enough to slow the ramp.
        let fake = Fake::new(1_000_000.0, 1_000_000.0);

        measure(&fake, &|_| {}).await.unwrap();

        for asked in [&fake.downloaded, &fake.uploaded] {
            let asked = asked.lock().unwrap();
            assert!(
                asked.iter().sum::<u64>() <= DIRECTION_CAP_BYTES,
                "{asked:?}"
            );
            assert!(asked.len() <= MOST_STEPS, "{asked:?}");
        }
    }

    #[tokio::test]
    async fn stops_a_slow_link_when_the_steps_have_taken_long_enough() {
        // 2 Mbit/s: 0.4 s, then 2 s steps. The fifth step takes the total past 7 s.
        let fake = Fake::new(2.0, 2.0);

        measure(&fake, &|_| {}).await.unwrap();

        assert_eq!(fake.downloaded.lock().unwrap().len(), 5);
        assert_eq!(fake.uploaded.lock().unwrap().len(), 5);
    }

    #[tokio::test]
    async fn ends_at_once_when_the_server_says_no() {
        let fake = Fake::new(100.0, 20.0).with_latencies(vec![Err(Failure::Unavailable)]);

        let outcome = measure(&fake, &|_| {}).await;

        assert_eq!(outcome.unwrap_err(), Failure::Unavailable);
        assert!(fake.downloaded.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn asks_the_first_request_again_when_it_gets_no_answer() {
        // The first request sets up the connection, and that fails now and then.
        let mut latencies = vec![Err(Failure::Offline), Ok((300, Some("WAW")))];
        latencies.extend((0..LATENCY_ROUNDS).map(|_| Ok((20, None))));
        let fake = Fake::new(100.0, 20.0).with_latencies(latencies);

        let test = measure(&fake, &|_| {}).await.unwrap();

        assert!(near(test.latency_ms, 20.0), "{test:?}");
        assert_eq!(test.server.as_deref(), Some("WAW"));
    }

    #[tokio::test]
    async fn ends_when_the_first_request_gets_no_answer_twice() {
        let fake = Fake::new(100.0, 20.0).with_latencies(vec![
            Err(Failure::Offline),
            Err(Failure::Offline),
            Ok((10, None)),
        ]);

        let outcome = measure(&fake, &|_| {}).await;

        assert_eq!(outcome.unwrap_err(), Failure::Offline);
        assert_eq!(
            fake.latencies.lock().unwrap().len(),
            1,
            "no more were tried"
        );
    }

    #[tokio::test]
    async fn asks_a_step_again_when_its_connection_was_lost() {
        let fake = Fake::new(100.0, 20.0);
        *fake.lose_next_downloads.lock().unwrap() = 1;

        let test = measure(&fake, &|_| {}).await.unwrap();

        assert!(near(test.download_mbps, 100.0), "{test:?}");
        let asked = fake.downloaded.lock().unwrap().clone();
        assert_eq!(
            asked.first(),
            Some(&FIRST_STEP_BYTES),
            "the same step was asked again: {asked:?}"
        );
    }

    #[tokio::test]
    async fn gives_up_on_a_step_that_is_lost_twice() {
        let fake = Fake::new(100.0, 20.0);
        *fake.lose_next_downloads.lock().unwrap() = 2;

        let outcome = measure(&fake, &|_| {}).await;

        assert_eq!(outcome.unwrap_err(), Failure::Offline);
        assert!(fake.uploaded.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn skips_a_round_trip_that_was_lost_after_the_first() {
        let mut latencies = vec![Ok((300, None)), Err(Failure::Offline)];
        latencies.extend((0..9).map(|_| Ok((20, None))));
        let fake = Fake::new(100.0, 20.0).with_latencies(latencies);

        let test = measure(&fake, &|_| {}).await.unwrap();

        assert!(near(test.latency_ms, 20.0), "{test:?}");
        assert_eq!(test.server, None, "no server said where it is");
    }

    #[tokio::test]
    async fn is_offline_when_every_round_trip_after_the_first_is_lost() {
        let mut latencies = vec![Ok((300, None))];
        latencies.extend((0..LATENCY_ROUNDS).map(|_| Err(Failure::Offline)));
        let fake = Fake::new(100.0, 20.0).with_latencies(latencies);

        let outcome = measure(&fake, &|_| {}).await;

        assert_eq!(outcome.unwrap_err(), Failure::Offline);
    }

    #[tokio::test]
    async fn ends_when_the_server_refuses_in_the_middle() {
        let mut fake = Fake::new(100.0, 20.0);
        fake.refuse_download = Some(Failure::Unavailable);

        let outcome = measure(&fake, &|_| {}).await;

        assert_eq!(outcome.unwrap_err(), Failure::Unavailable);
        assert!(fake.uploaded.lock().unwrap().is_empty());
    }

    #[test]
    fn runs_one_test_at_a_time() {
        let tests = SpeedTests::default();
        assert_eq!(tests.status(), SpeedTestStatus::Idle);

        assert!(tests.begin());
        assert!(!tests.begin(), "one is running");
        assert!(matches!(tests.status(), SpeedTestStatus::Running { .. }));

        tests.set(failed(Failure::Offline));
        assert!(tests.begin(), "a test that ended does not block the next");
    }

    #[test]
    fn tells_the_person_in_plain_words_why_a_test_failed() {
        let SpeedTestStatus::Failed { message } = failed(Failure::Unavailable) else {
            panic!("not failed");
        };
        assert_eq!(message, UNAVAILABLE);
        let SpeedTestStatus::Failed { message } = failed(Failure::Offline) else {
            panic!("not failed");
        };
        assert_eq!(message, OFFLINE);
    }

    /// One request that a fake server saw: the lines of its head and how many body bytes came.
    type Seen = Arc<Mutex<Vec<(String, usize)>>>;

    /// A server on this PC that answers every request with what `reply` makes of its first line.
    async fn serve(reply: fn(&str) -> Vec<u8>) -> (String, Seen) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let seen: Seen = Arc::default();
        let record = Arc::clone(&seen);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let record = Arc::clone(&record);
                tokio::spawn(async move {
                    let mut head = Vec::new();
                    let mut byte = [0_u8; 1];
                    while !head.ends_with(b"\r\n\r\n") {
                        if stream.read_exact(&mut byte).await.is_err() {
                            return;
                        }
                        head.push(byte[0]);
                    }
                    let head = String::from_utf8_lossy(&head).into_owned();
                    let length = head
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(str::to_owned)
                        })
                        .and_then(|value| value.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    let mut body = vec![0_u8; length];
                    if stream.read_exact(&mut body).await.is_err() {
                        return;
                    }
                    let first = head.lines().next().unwrap_or_default().to_owned();
                    record.lock().unwrap().push((head, length));
                    let _ = stream.write_all(&reply(&first)).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        (origin, seen)
    }

    fn answer(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {status}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        out.extend_from_slice(body);
        out
    }

    fn zeros_of_the_size_asked(first_line: &str) -> Vec<u8> {
        let size = first_line
            .split("bytes=")
            .nth(1)
            .and_then(|rest| rest.split(' ').next())
            .and_then(|digits| digits.parse::<usize>().ok());
        match size {
            Some(size) => answer("200 OK", "colo: WAW\r\n", &vec![0; size]),
            None => answer("200 OK", "colo: WAW\r\n", b""),
        }
    }

    #[tokio::test]
    async fn gets_the_place_the_zeros_and_the_times_from_a_server() {
        let (origin, seen) = serve(zeros_of_the_size_asked).await;
        let cloudflare = Cloudflare::new(origin).unwrap();

        let probe = cloudflare.latency().await.unwrap();
        let download = cloudflare.download(5_000).await;
        let upload = cloudflare.upload(7_000).await;

        assert_eq!(probe.place.as_deref(), Some("WAW"));
        assert!(download.is_ok(), "{download:?}");
        assert!(upload.is_ok(), "{upload:?}");
        let seen = seen.lock().unwrap();
        assert!(
            seen[0].0.starts_with("GET /__down?bytes=0 "),
            "{}",
            seen[0].0
        );
        assert!(
            seen[1].0.starts_with("GET /__down?bytes=5000 "),
            "{}",
            seen[1].0
        );
        assert!(seen[2].0.starts_with("POST /__up "), "{}", seen[2].0);
        assert_eq!(seen[2].1, 7_000, "the zeros that were said to be sent");
        assert!(
            seen[2]
                .0
                .to_ascii_lowercase()
                .contains("content-type: application/octet-stream"),
            "{}",
            seen[2].0
        );
    }

    #[tokio::test]
    async fn sends_nothing_that_says_who_the_person_is() {
        let (origin, seen) = serve(zeros_of_the_size_asked).await;
        let cloudflare = Cloudflare::new(origin).unwrap();
        cloudflare.latency().await.unwrap();
        cloudflare.upload(10).await.unwrap();

        let heads: Vec<String> = seen
            .lock()
            .unwrap()
            .iter()
            .map(|(head, _)| head.to_ascii_lowercase())
            .collect();

        for head in heads {
            for header in head.lines().skip(1).filter(|line| !line.is_empty()) {
                let name = header.split(':').next().unwrap_or_default();
                assert!(
                    [
                        "host",
                        "user-agent",
                        "accept",
                        "content-type",
                        "content-length"
                    ]
                    .contains(&name),
                    "unexpected header {name}"
                );
            }
            assert!(
                !head.contains("authorization") && !head.contains("cookie"),
                "{head}"
            );
        }
    }

    #[tokio::test]
    async fn treats_a_refusal_as_not_available() {
        let refusals: [fn(&str) -> Vec<u8>; 3] = [
            |_| answer("429 Too Many Requests", "", b"no"),
            |_| answer("403 Forbidden", "", b"no"),
            |_| answer("500 Server Error", "", b"no"),
        ];
        for refusal in refusals {
            let (origin, _) = serve(refusal).await;
            let cloudflare = Cloudflare::new(origin).unwrap();

            assert_eq!(cloudflare.latency().await.err(), Some(Failure::Unavailable));
            assert_eq!(
                cloudflare.download(100).await.err(),
                Some(Failure::Unavailable)
            );
            assert_eq!(
                cloudflare.upload(100).await.err(),
                Some(Failure::Unavailable)
            );
        }
    }

    #[tokio::test]
    async fn treats_a_redirect_as_not_available() {
        let (origin, seen) =
            serve(|_| answer("302 Found", "location: http://127.0.0.1:1/\r\n", b"")).await;
        let cloudflare = Cloudflare::new(origin).unwrap();

        assert_eq!(
            cloudflare.download(100).await.err(),
            Some(Failure::Unavailable)
        );
        assert_eq!(
            seen.lock().unwrap().len(),
            1,
            "the redirect was not followed"
        );
    }

    #[tokio::test]
    async fn treats_a_file_of_the_wrong_size_as_not_available() {
        let (origin, _) = serve(|_| answer("200 OK", "", &[0; 10])).await;
        let cloudflare = Cloudflare::new(origin).unwrap();

        assert_eq!(
            cloudflare.download(100).await.err(),
            Some(Failure::Unavailable)
        );
    }

    #[tokio::test]
    async fn shows_no_place_that_is_not_a_short_code() {
        let (origin, _) = serve(|_| answer("200 OK", "colo: <b>Warsaw</b>\r\n", b"")).await;
        let cloudflare = Cloudflare::new(origin).unwrap();

        assert_eq!(cloudflare.latency().await.unwrap().place, None);
    }

    fn near_ms(time: Duration, ms: f64) -> bool {
        (time.as_secs_f64() * 1000.0 - ms).abs() < 0.001
    }

    #[test]
    fn adds_up_the_time_the_server_says_it_spent() {
        let header = ["cfSpeedEdge;dur=5, cfSpeedWorker;dur=25.5"];

        assert!(near_ms(server_time_in(header.into_iter()), 30.5));
    }

    #[test]
    fn counts_every_server_timing_header_but_only_the_parts_spent_at_the_server() {
        let headers = [
            "cfSpeedEdge;dur=4, cfSpeedWorker;dur=21",
            r#"cfL4;desc="?proto=TCP&rtt=23355&min_rtt=23086";dur=900, other;dur=50"#,
        ];

        assert!(near_ms(server_time_in(headers.into_iter()), 25.0));
    }

    #[test]
    fn takes_nothing_off_for_a_time_that_is_not_a_time() {
        for header in [
            "cfSpeedWorker;dur=-5",
            "cfSpeedWorker;dur=NaN",
            "cfSpeedWorker;dur=99999",
            "cfSpeedWorker;dur=abc",
            "cfSpeedWorker",
            "",
        ] {
            assert_eq!(
                server_time_in([header].into_iter()),
                Duration::ZERO,
                "{header:?}"
            );
        }
        assert_eq!(server_time_in(std::iter::empty()), Duration::ZERO);
    }

    #[tokio::test]
    async fn takes_the_time_the_server_spent_off_the_delay() {
        let (origin, _) =
            serve(|_| answer("200 OK", "server-timing: cfSpeedWorker;dur=10000\r\n", b"")).await;
        let cloudflare = Cloudflare::new(origin).unwrap();

        let probe = cloudflare.latency().await.unwrap();

        assert_eq!(
            probe.took,
            Duration::ZERO,
            "a server cannot take longer than the round trip"
        );
    }

    #[tokio::test]
    async fn reads_the_place_from_either_name_of_the_header() {
        let (origin, _) = serve(|_| answer("200 OK", "cf-meta-colo: FRA\r\n", b"")).await;
        let cloudflare = Cloudflare::new(origin).unwrap();

        assert_eq!(
            cloudflare.latency().await.unwrap().place.as_deref(),
            Some("FRA")
        );
    }

    #[tokio::test]
    async fn is_offline_when_nothing_answers() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let cloudflare = Cloudflare::new(origin).unwrap();

        assert_eq!(cloudflare.latency().await.err(), Some(Failure::Offline));
    }
    /// Moves up to 200 MB to and from Cloudflare. Run by hand: `cargo test -p spiderred-desktop
    /// speed_test -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "uses the internet and moves up to 200 MB"]
    async fn measures_against_the_real_servers() {
        let cloudflare = Cloudflare::new(ORIGIN.to_owned()).unwrap();
        let reports = Mutex::new(Vec::new());

        let test = measure(&cloudflare, &collect(&reports)).await.unwrap();

        println!("{test:?}");
        println!("{}", result(Timestamp::now(), test.clone()).summary);
        assert!(
            test.download_mbps > 0.1 && test.upload_mbps > 0.1,
            "{test:?}"
        );
        assert!(
            test.latency_ms > 0.0 && test.latency_ms < 5_000.0,
            "{test:?}"
        );
        assert!(speed_test_server_is_a_short_code(test.server.as_deref()));
    }

    fn speed_test_server_is_a_short_code(server: Option<&str>) -> bool {
        server.is_none_or(|place| clean_place(place).is_some())
    }
}
