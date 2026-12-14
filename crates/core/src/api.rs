//! Wire types of the HTTP API (`/api/v1`).
//!
//! Every type the UI receives or sends is defined here, once. TypeScript versions are generated
//! into `web/src/api/generated/` by `bun run gen:types`. Never hand-write them.
//!
//! Conventions: camelCase JSON, RFC 3339 timestamps, list responses wrapped as `{ "items": [] }`.

use std::collections::BTreeMap;

use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;

/// Answer of `GET /api/v1/health`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Health {
    /// Always `"ok"` when the server answers.
    pub status: String,
    /// Backend version.
    pub version: String,
    /// Seconds since the backend started.
    pub uptime_secs: u64,
    /// Where this backend runs (ADR-020).
    pub mode: BackendMode,
}

/// What the desktop app's `api_connection` command tells its own window: where the backend
/// listens and the token every request must carry (ADR-019). It is not an answer of the HTTP API.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DesktopConnection {
    /// Where the backend listens, for example `http://127.0.0.1:51234`.
    pub base_url: String,
    /// The bearer token.
    pub token: String,
}

// By hand, so that the token never reaches a log through `{:?}`.
impl std::fmt::Debug for DesktopConnection {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DesktopConnection")
            .field("base_url", &self.base_url)
            .field("token", &"<hidden>")
            .finish()
    }
}

/// Whether the desktop app can reach its backend. The `helper_status` command answers with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum HelperStatus {
    /// The backend answers.
    Running,
    /// The service is installed but does not answer. Windows starts it again after a crash.
    Stopped,
}

/// Where a backend runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BackendMode {
    /// As the Windows Service, with the rights it needs for per-program data.
    Service,
    /// Inside the desktop app or a console program, with the rights of the signed-in user.
    InProcess,
}

/// How this PC is connected to the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AdapterKind {
    /// Wireless (Wi-Fi).
    Wifi,
    /// Network cable.
    Ethernet,
    /// Anything else (VPN, mobile broadband, ...).
    Other,
}

/// How fast the whole home uses its internet link, read from the router.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HomeTraffic {
    /// Bytes per second coming in from the internet.
    pub download_bytes_per_sec: u64,
    /// Bytes per second going out to the internet.
    pub upload_bytes_per_sec: u64,
    /// When the speed was measured.
    pub measured_at: Timestamp,
}

/// How fast data moves, in bytes per second.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Speed {
    /// Bytes per second coming in.
    pub download_bytes_per_sec: u64,
    /// Bytes per second going out.
    pub upload_bytes_per_sec: u64,
}

/// One point of the live speed chart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LivePoint {
    /// When the speed was measured.
    pub at: Timestamp,
    /// What this PC moves, read from its network adapter.
    pub this_pc: Speed,
    /// What the whole home moves, when the router shares it (the latest reading).
    pub whole_home: Option<Speed>,
}

/// Answer of `GET /api/v1/live`: the last minutes of speed. The newest point also arrives with
/// every `live.changed` event.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LiveSpeed {
    /// How far apart the points are, in milliseconds.
    pub interval_ms: u32,
    /// The points, oldest first.
    pub points: Vec<LivePoint>,
}

/// Answer of `GET /api/v1/network`: the network this PC is on right now.
#[allow(
    clippy::struct_excessive_bools,
    reason = "flat JSON flags are the clearest API shape"
)]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NetworkSummary {
    /// `false` when this PC has no usable network connection.
    pub connected: bool,
    /// Cable or Wi-Fi.
    pub adapter_kind: Option<AdapterKind>,
    /// Short adapter name, for example `Ethernet`.
    pub adapter_name: Option<String>,
    /// Longer adapter description, for example the chip name.
    pub adapter_description: Option<String>,
    /// This PC's address on the network (IPv4 preferred).
    pub local_ip: Option<String>,
    /// The network in CIDR form, for example `192.168.1.0/24`.
    pub subnet: Option<String>,
    /// The router's address.
    pub gateway_ip: Option<String>,
    /// DNS servers this PC uses.
    pub dns_servers: Vec<String>,
    /// Devices known on this network, online or not.
    pub device_count: u32,
    /// Devices seen right now.
    pub online_device_count: u32,
    /// A search of the network (see [`Settings::discovery_enabled`]) is running now.
    pub searching: bool,
    /// The network has more than 1,022 addresses, so a search asks only the 254 around this PC.
    pub search_limited: bool,
    /// This is not the home network SpiderRed remembers, so a search does not run here until
    /// the person says this network is theirs too.
    pub other_network: bool,
    /// When the last search ended. `None` if none has finished since SpiderRed started.
    pub last_search_at: Option<Timestamp>,
    /// How fast the whole home uses the internet. `None` until measured, and while search is off.
    pub home_traffic: Option<HomeTraffic>,
    /// Whether the router shares its byte counters: `true` yes, `false` no, `None` not checked
    /// yet (or search is off).
    pub router_shares_traffic: Option<bool>,
}

/// How good one link is, in one word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum QualityLevel {
    /// Fast, and nothing is lost.
    Good,
    /// Slower than it should be, or a few packets are lost.
    Poor,
    /// Slow, or many packets are lost.
    Bad,
}

/// What the echo requests to one address show over the last minutes (ADR-041).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LinkQuality {
    /// The address that was asked.
    pub address: String,
    /// How good it is, or `None` while there are too few answers to say, or when the address
    /// never answers at all (see `silent`).
    pub level: Option<QualityLevel>,
    /// The address has not answered a single request since SpiderRed started asking it. Some
    /// routers and servers ignore echo requests on purpose, so this says nothing about the
    /// connection.
    pub silent: bool,
    /// How many requests are counted.
    pub samples: u32,
    /// How many of them got no answer, in percent.
    pub loss_percent: f64,
    /// The average time to an answer in milliseconds, or `None` when none came.
    pub average_ms: Option<f64>,
    /// The time that 19 of 20 answers beat, in milliseconds.
    pub slowest_ms: Option<f64>,
    /// How much the time changes from one answer to the next, in milliseconds.
    pub jitter_ms: Option<f64>,
    /// The time of each request, oldest first, one every few seconds. `None` is a lost request.
    pub recent_ms: Vec<Option<f64>>,
}

/// Answer of `GET /api/v1/quality`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Quality {
    /// The check is switched on (see [`Settings::quality_check`]).
    pub enabled: bool,
    /// The way to the router.
    pub home: Option<LinkQuality>,
    /// The way to the name server that this PC uses on the internet. `None` when this PC asks
    /// its router for names, so there is nothing beyond the router to ask.
    pub internet: Option<LinkQuality>,
    /// What it means, in plain words.
    pub summary: String,
    /// How many seconds apart the requests are.
    pub every_seconds: u32,
}

/// What the echo requests to one address showed in one bucket of the history.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct QualityPoint {
    /// How many requests were sent.
    pub samples: u32,
    /// How many got no answer, in percent.
    pub loss_percent: f64,
    /// The average time to an answer in milliseconds, or `None` when none came.
    pub average_ms: Option<f64>,
    /// The slowest answer in milliseconds, or `None` when none came.
    pub slowest_ms: Option<f64>,
}

/// One bucket of the quality history. A link that was not asked in the bucket is `None`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct QualityBucket {
    /// When the bucket starts.
    pub start: Timestamp,
    /// The way to the router.
    pub home: Option<QualityPoint>,
    /// The way to the name server on the internet.
    pub internet: Option<QualityPoint>,
}

/// Answer of `GET /api/v1/history/quality`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct QualityHistory {
    /// The range that was asked for.
    pub range: HistoryRange,
    /// How long one bucket is.
    pub resolution: HistoryResolution,
    /// Every bucket of the range, oldest first, also the ones with no data.
    pub items: Vec<QualityBucket>,
}

/// What kind of thing a line of the live feed tells about (ADR-043).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FeedKind {
    /// A program on this PC opened a connection.
    Connection,
    /// A program or a device looked up the address of a website.
    Lookup,
    /// A lookup of a device was blocked by a rule or a list.
    Blocked,
    /// A program moved a noticeable amount of data.
    Data,
    /// A device joined the network or left it.
    Device,
}

/// One line of the live feed. Kept in memory only; it is never written to disk (ADR-043).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FeedEntry {
    /// Grows with every line. Ask for `after=<id>` to get only newer ones. Starts again from 1
    /// when the backend restarts.
    pub id: u64,
    /// When it happened.
    pub at: Timestamp,
    /// What kind of thing it is.
    pub kind: FeedKind,
    /// Who did it: a program on this PC or a device at home.
    pub who: String,
    /// What happened, in plain words.
    pub text: String,
    /// The program on this PC the line is about, for "What is this?".
    pub program: Option<String>,
    /// The website the line is about, for "What is this?".
    pub website: Option<String>,
    /// The address on the other side, or the device that asked. Shown in the details only.
    pub address: Option<String>,
    /// The port on the other side. Shown in the details only.
    pub port: Option<u16>,
    /// What the port is for, in words. `None` when it is not a well known one.
    pub service: Option<String>,
    /// How much data moved, for a line about data.
    pub bytes: Option<u64>,
}

/// Answer of `GET /api/v1/feed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FeedList {
    /// The newest lines, oldest first.
    pub items: Vec<FeedEntry>,
    /// The id of the newest line there is, also when `items` is empty.
    pub latest_id: u64,
    /// Plain words for the programs and websites in `items`, said once per name.
    pub about: ConnectionAbout,
}

/// One program and one place it is connected to right now. Several connections of the same
/// program to the same address are one row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OpenConnection {
    /// Program name to show, the same as in [`Connection::program`].
    pub program: String,
    /// What the other side is.
    pub remote_kind: RemoteKind,
    /// Name to show for the other side: a website, a device, "This PC" or "Internet".
    pub remote_name: String,
    /// The address of the other side.
    pub address: String,
    /// The port on the other side. When the program uses several, the one of its oldest
    /// connection.
    pub port: u16,
    /// What the port is for, in words. `None` when it is not a well known one.
    pub service: Option<String>,
    /// How many connections the row holds.
    pub connections: u32,
    /// When SpiderRed first saw the oldest of them open.
    pub opened_at: Timestamp,
    /// The oldest was already open when SpiderRed first looked, so it was opened earlier than
    /// `opened_at` says.
    pub opened_before_start: bool,
    /// Bytes that came in with this place since SpiderRed saw the row open. `None` when data per
    /// program is not measured, as without the background helper.
    pub received_bytes: Option<u64>,
    /// Bytes that went out, as `received_bytes`.
    pub sent_bytes: Option<u64>,
}

/// Answer of `GET /api/v1/feed/open`: what is connected right now (ADR-048).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OpenConnectionList {
    /// The rows, the ones that moved the most data first.
    pub items: Vec<OpenConnection>,
    /// `false` when data per program cannot be measured right now. The rows have no bytes then.
    pub usage_measured: bool,
    /// Plain words for the programs and websites in `items`, said once per name.
    pub about: ConnectionAbout,
}

/// What the desktop app sends to `POST /api/v1/speed-tests` after a speed test (ADR-042).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NewSpeedTest {
    /// How fast data came in, in megabits per second.
    pub download_mbps: f64,
    /// How fast data went out, in megabits per second.
    pub upload_mbps: f64,
    /// How long one round trip to the test server took, in milliseconds.
    pub latency_ms: f64,
    /// The place of the test server, for example `WAW` (Warsaw). `None` when it did not say.
    pub server: Option<String>,
}

/// The outcome of one speed test.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SpeedTestResult {
    /// When the test ended.
    pub at: Timestamp,
    /// How fast data came in, in megabits per second.
    pub download_mbps: f64,
    /// How fast data went out, in megabits per second.
    pub upload_mbps: f64,
    /// How long one round trip to the test server took, in milliseconds.
    pub latency_ms: f64,
    /// The place of the test server, for example `WAW`. `None` when it did not say.
    pub server: Option<String>,
    /// What the speed means for the person, in plain words.
    pub summary: String,
}

/// Answer of `GET /api/v1/speed-tests`: the newest tests first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SpeedTestList {
    /// The tests, newest first.
    pub items: Vec<SpeedTestResult>,
}

/// Which part of a speed test is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SpeedTestStep {
    /// Measuring how quickly the test server answers.
    Latency,
    /// Measuring how fast data comes in.
    Download,
    /// Measuring how fast data goes out.
    Upload,
}

/// Where the speed test stands.
///
/// The desktop app answers this to its own window through a Tauri command. The HTTP API never
/// does, because the test makes a call to the internet and only the app makes those (ADR-042).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum SpeedTestStatus {
    /// No test since the app started.
    Idle,
    /// A test is running.
    Running {
        /// The part that is running.
        step: SpeedTestStep,
        /// The speed of the latest measurement in megabits per second, once there is one.
        mbps: Option<f64>,
    },
    /// The last test worked.
    Done {
        /// What it found.
        result: SpeedTestResult,
    },
    /// The last test did not work.
    Failed {
        /// What the person sees, in plain words.
        message: String,
    },
}

/// Answer of `GET /api/v1/settings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "a flat list of independent switches, each its own JSON field"
)]
pub struct Settings {
    /// "Search my network" is on: SpiderRed asks every address on the home network who is
    /// there (ADR-015). Off by default.
    pub discovery_enabled: bool,
    /// Show a notification when a new device joins the network. On by default.
    pub notify_new_devices: bool,
    /// How many days of history to keep: one of [`HISTORY_DAYS_CHOICES`]. 30 by default.
    pub history_days: u16,
    /// Show a short summary of the week as a notification, once a week (ADR-026). Off by
    /// default.
    pub weekly_digest: bool,
    /// This PC is the home's name server: devices send their name lookups through it and
    /// SpiderRed counts them (ADR-027). Off by default, and only possible while the background
    /// helper runs.
    pub dns_sensor: bool,
    /// The desktop app looks for a new version of SpiderRed once a day (ADR-028). On by
    /// default. It never installs by itself.
    pub check_updates: bool,
    /// SpiderRed sends a small echo request to the router and to the name server this PC uses
    /// every few seconds, to see how good the connection is (ADR-041). On by default.
    pub quality_check: bool,
    /// How many seconds pass between two readings of the speed of this PC for the live chart
    /// (ADR-040): one of [`LIVE_INTERVAL_CHOICES`]. 2 by default.
    pub live_interval_secs: u16,
}

/// The numbers of seconds between two speed readings that a person can choose.
pub const LIVE_INTERVAL_CHOICES: [u16; 4] = [1, 2, 5, 10];

/// Seconds between two speed readings until the person chooses otherwise.
pub const DEFAULT_LIVE_INTERVAL_SECS: u16 = 2;

/// The numbers of days the history can be kept for (ADR-022): a week, a month, three months, a
/// year.
pub const HISTORY_DAYS_CHOICES: [u16; 4] = [7, 30, 90, 365];

/// How many days of history are kept until the user chooses otherwise.
pub const DEFAULT_HISTORY_DAYS: u16 = 30;

impl Default for Settings {
    fn default() -> Self {
        Self {
            discovery_enabled: false,
            notify_new_devices: true,
            history_days: DEFAULT_HISTORY_DAYS,
            weekly_digest: false,
            dns_sensor: false,
            check_updates: true,
            quality_check: true,
            live_interval_secs: DEFAULT_LIVE_INTERVAL_SECS,
        }
    }
}

/// Body of `PATCH /api/v1/settings`. Only the fields you send change.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct UpdateSettingsRequest {
    /// Turn "Search my network" on or off. Absent means unchanged.
    #[serde(default)]
    #[ts(optional)]
    pub discovery_enabled: Option<bool>,
    /// Turn the new-device notification on or off. Absent means unchanged.
    #[serde(default)]
    #[ts(optional)]
    pub notify_new_devices: Option<bool>,
    /// Keep history for this many days: 7, 30, 90 or 365. Older history is deleted right away.
    /// Absent means unchanged.
    #[serde(default)]
    #[ts(optional)]
    pub history_days: Option<u16>,
    /// Turn the weekly summary notification on or off. Absent means unchanged.
    #[serde(default)]
    #[ts(optional)]
    pub weekly_digest: Option<bool>,
    /// Turn the DNS sensor on or off. Turning it on needs the background helper (422
    /// otherwise). Absent means unchanged.
    #[serde(default)]
    #[ts(optional)]
    pub dns_sensor: Option<bool>,
    /// Turn the daily look for a new version on or off. Absent means unchanged.
    #[serde(default)]
    #[ts(optional)]
    pub check_updates: Option<bool>,
    /// Turn the connection quality check on or off. Absent means unchanged.
    #[serde(default)]
    #[ts(optional)]
    pub quality_check: Option<bool>,
    /// Seconds between two speed readings: 1, 2, 5 or 10. Absent means unchanged.
    #[serde(default)]
    #[ts(optional)]
    pub live_interval_secs: Option<u16>,
}

/// Where the look for a new version stands.
///
/// The desktop app answers this to its own window through a Tauri command. The HTTP API never
/// does, because the background service makes no calls to the internet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateStatus {
    /// The version that is running, for example `0.1.0`.
    pub current_version: String,
    /// What the app knows about newer versions.
    pub phase: UpdatePhase,
}

/// What the app knows about newer versions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum UpdatePhase {
    /// No look yet since the app started.
    NotChecked,
    /// Looking right now.
    Checking,
    /// The last look found nothing newer.
    UpToDate {
        /// When that look finished.
        checked_at: Timestamp,
    },
    /// A newer version can be installed.
    Available {
        /// The newer version, for example `0.2.0`.
        version: String,
        /// What changed, in the words of the release notes. May be empty.
        notes: String,
    },
    /// Downloading and starting the installer. The app closes when it is done.
    Installing,
    /// The last look or install did not work. Nothing was changed.
    Failed {
        /// What to tell the user, in plain words.
        message: String,
    },
}

/// What a device probably is. A guess, see [`crate::device_kind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DeviceKind {
    /// The router.
    Router,
    /// A desktop or laptop computer.
    Computer,
    /// A phone.
    Phone,
    /// A tablet.
    Tablet,
    /// A TV or a TV stick.
    Tv,
    /// A speaker.
    Speaker,
    /// A printer.
    Printer,
    /// A game console.
    GameConsole,
    /// A camera.
    Camera,
    /// A smart bulb, plug or other smart-home gadget.
    SmartHome,
    /// A network drive.
    Storage,
    /// SpiderRed cannot tell.
    Unknown,
}

/// A device on the local network.
#[allow(
    clippy::struct_excessive_bools,
    reason = "flat JSON flags are the clearest API shape"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Device {
    /// Stable identifier.
    pub id: i64,
    /// Hardware address, lowercase `aa:bb:cc:dd:ee:ff`.
    pub mac: String,
    /// The hardware addresses of entries that were merged into this device, oldest first.
    pub other_macs: Vec<String>,
    /// Name to show: the user's name, else "Your router" / "This PC", else the name the device
    /// gave itself, else "Unnamed device".
    pub name: String,
    /// The name the user gave, if any.
    pub user_name: Option<String>,
    /// The name the device gave itself when asked (needs "Search my network").
    pub discovered_name: Option<String>,
    /// The model the device reported, if it did.
    pub model: Option<String>,
    /// Who made the device's network chip, for example "Samsung". `None` for private addresses
    /// and makers that are not in the bundled list.
    pub vendor: Option<String>,
    /// What the device probably is.
    pub kind: DeviceKind,
    /// This device is the router.
    pub is_router: bool,
    /// This device is the PC running SpiderRed.
    pub is_this_pc: bool,
    /// The device uses a random ("private") hardware address, so it may show up as several devices.
    pub uses_private_address: bool,
    /// Seen on the network right now.
    pub online: bool,
    /// Current addresses (IPv4 first); last known ones when offline.
    pub ips: Vec<String>,
    /// When SpiderRed first saw it.
    pub first_seen: Timestamp,
    /// When it was last confirmed on the network (updated about once a minute).
    pub last_seen: Timestamp,
    /// How the device is connected to the router, as the router says. `None` when no router
    /// connector reads it (ADR-035).
    pub link: Option<DeviceLink>,
}

/// The Wi-Fi band a device is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WifiBand {
    /// 2.4 GHz: slower, reaches further.
    Ghz24,
    /// 5 GHz: faster, reaches less far.
    Ghz5,
}

/// How a device is connected to the router.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum DeviceLink {
    /// By a cable.
    Wired {
        /// The number of the router's port, when the router says.
        port: Option<u8>,
    },
    /// Over Wi-Fi.
    Wifi {
        /// The band.
        band: WifiBand,
        /// The signal in dBm (for example -60), when the router says. Closer to 0 is stronger.
        signal_dbm: Option<i16>,
    },
}

/// Answer of `GET /api/v1/devices`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceList {
    /// All known devices, most relevant first.
    pub items: Vec<Device>,
}

/// Where something that a device said about itself came from (ADR-015, ADR-035).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum NameSource {
    /// The device announced itself with mDNS (Apple, Google, printers, many smart devices).
    Mdns,
    /// The device described itself over UPnP.
    Ssdp,
    /// The device answered a Windows name request (PCs, NAS boxes, printers).
    Netbios,
    /// A name server at home knows the device by its address.
    Dns,
    /// The router's own list of devices.
    Router,
}

/// What one source said about a device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceSource {
    /// Who said it.
    pub source: NameSource,
    /// The name it gave.
    pub name: Option<String>,
    /// The model it gave.
    pub model: Option<String>,
}

/// Answer of `GET /api/v1/devices/{id}`: the device, and everything the network told about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceDetail {
    /// The device, as in the list.
    pub device: Device,
    /// What each source said about it, one entry per source.
    pub sources: Vec<DeviceSource>,
    /// Services it offers, such as `_googlecast._tcp`, sorted.
    pub services: Vec<String>,
}

/// Body of `POST /api/v1/devices/{id}/merge`: the device in the address stays, and the device
/// with `other_id` becomes part of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct MergeDeviceRequest {
    /// The device that is really the same one.
    pub other_id: i64,
}

/// Body of `PATCH /api/v1/devices/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct UpdateDeviceRequest {
    /// New name (trimmed, 1 to 64 characters), or `null` to remove the name. The key must be present.
    #[serde(deserialize_with = "present_nullable")]
    pub name: Option<String>,
}

/// Makes a nullable field required: a missing key is an error instead of silently `None`.
fn present_nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

/// Who is on the other end of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RemoteKind {
    /// This PC talking to itself over its network address.
    ThisPc,
    /// A known device on the local network.
    Device,
    /// An address on the local network that SpiderRed has no device for.
    LocalUnknown,
    /// A server on the internet whose name this PC looked up. The name is a guess from that
    /// lookup (ADR-021).
    Website,
    /// A server on the internet with no name known.
    Internet,
}

/// One active connection of a program on this PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Connection {
    /// Program name to show, for example `chrome`.
    pub program: String,
    /// Windows process id.
    pub process_id: u32,
    /// This PC's address.
    pub local_address: String,
    /// This PC's port.
    pub local_port: u16,
    /// The other side's address.
    pub remote_address: String,
    /// The other side's port.
    pub remote_port: u16,
    /// What the other side is.
    pub remote_kind: RemoteKind,
    /// Name to show for the other side: a device name, "This PC", or "Internet".
    pub remote_name: String,
    /// What the other side's port is for, in words that finish "for …", for example
    /// "secure web pages". `None` for a port that is not well known.
    pub service: Option<String>,
}

/// Answer of `GET /api/v1/connections`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConnectionList {
    /// Active connections.
    pub items: Vec<Connection>,
    /// Plain words for the programs and websites in `items`. Said once per name, not once per
    /// connection.
    pub about: ConnectionAbout,
}

/// Plain words for the names in a list of connections. A name that nothing is known about is
/// not in the map.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConnectionAbout {
    /// By program name, as in [`Connection::program`].
    pub programs: BTreeMap<String, About>,
    /// By website name, as in [`Connection::remote_name`] when the other side is a website.
    pub websites: BTreeMap<String, About>,
}

/// How fast one program is using the network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProgramTraffic {
    /// Program name to show, the same as in [`Connection::program`].
    pub program: String,
    /// Bytes per second coming in.
    pub download_bytes_per_sec: u64,
    /// Bytes per second going out.
    pub upload_bytes_per_sec: u64,
}

/// Answer of `GET /api/v1/traffic`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TrafficList {
    /// `false` when this PC's traffic per program cannot be measured right now, for example
    /// because the background service is not running. `items` is empty then.
    pub available: bool,
    /// The programs that used the network in the last few seconds, busiest first.
    pub items: Vec<ProgramTraffic>,
}

/// A message for the person at the PC, for example "a new device joined".
///
/// A backend that runs as a service cannot show notifications itself (it has no desktop), so
/// the desktop app fetches these and shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Alert {
    /// Grows with every alert. Ask for `after=<id>` to get only newer ones. Starts again from
    /// 1 when the backend restarts.
    pub id: u64,
    /// One short line.
    pub title: String,
    /// What happened, in plain words.
    pub body: String,
    /// When it happened.
    pub created_at: Timestamp,
    /// The page of the app that says more, for when the person clicks the notification.
    /// `None` when the alert has none.
    pub link: Option<AlertLink>,
}

/// Where a click on an alert leads in the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "page")]
#[ts(export)]
pub enum AlertLink {
    /// The page of one device.
    Device {
        /// The device, as in [`Device::id`].
        id: i64,
    },
    /// The list of devices.
    Devices,
    /// The Blocking page.
    Blocking,
    /// The page about the past, where the weekly summary is.
    Past,
}

/// Answer of `GET /api/v1/alerts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AlertList {
    /// The newest alerts, oldest first. Only the last few are kept.
    pub items: Vec<Alert>,
}

/// How far back a history view looks. Each range ends now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum HistoryRange {
    /// The last 60 minutes, minute by minute.
    Hour,
    /// The last 24 hours, hour by hour.
    Day,
    /// The last 7 days, hour by hour.
    Week,
    /// The last 30 days, day by day.
    Month,
    /// The last 365 days, day by day.
    Year,
}

impl HistoryRange {
    /// The range a name in a query string stands for.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "hour" => Some(Self::Hour),
            "day" => Some(Self::Day),
            "week" => Some(Self::Week),
            "month" => Some(Self::Month),
            "year" => Some(Self::Year),
            _ => None,
        }
    }

    /// How long a bucket of this range is.
    pub const fn resolution(self) -> HistoryResolution {
        match self {
            Self::Hour => HistoryResolution::Minute,
            Self::Day | Self::Week => HistoryResolution::Hour,
            Self::Month | Self::Year => HistoryResolution::Day,
        }
    }

    /// How many buckets the range holds.
    pub const fn buckets(self) -> usize {
        match self {
            Self::Hour => 60,
            Self::Day => 24,
            Self::Week => 168,
            Self::Month => 30,
            Self::Year => 365,
        }
    }
}

/// How long one bucket of history is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum HistoryResolution {
    /// One minute.
    Minute,
    /// One hour, starting on the hour of this PC's time zone.
    Hour,
    /// One day, starting at midnight of this PC's time zone.
    Day,
}

impl HistoryResolution {
    /// The name used in the database.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Minute => "minute",
            Self::Hour => "hour",
            Self::Day => "day",
        }
    }
}

/// Data used in one bucket of time. Seconds of measuring say how much of the bucket was really
/// watched, so "nothing measured" is not shown as "nothing used".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UsageBucket {
    /// When the bucket starts.
    pub start: Timestamp,
    /// How many seconds of the bucket SpiderRed was running.
    pub watched_seconds: u32,
    /// Bytes this PC downloaded.
    pub this_pc_received_bytes: u64,
    /// Bytes this PC uploaded.
    pub this_pc_sent_bytes: u64,
    /// How many seconds this PC's traffic could be measured.
    pub this_pc_measured_seconds: u32,
    /// Bytes the whole home downloaded, from the router's counters.
    pub home_received_bytes: u64,
    /// Bytes the whole home uploaded.
    pub home_sent_bytes: u64,
    /// How many seconds the router's counters could be read.
    pub home_measured_seconds: u32,
}

/// Answer of `GET /api/v1/history/usage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UsageHistory {
    /// The range that was asked for.
    pub range: HistoryRange,
    /// How long one bucket is.
    pub resolution: HistoryResolution,
    /// Every bucket of the range, oldest first, also the ones with no data.
    pub items: Vec<UsageBucket>,
}

/// What one program or website used over a range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NamedUsage {
    /// Program or website name.
    pub name: String,
    /// Bytes downloaded.
    pub received_bytes: u64,
    /// Bytes uploaded.
    pub sent_bytes: u64,
    /// Plain words for the name. For a group of websites this is the service they belong to.
    pub about: Option<About>,
    /// The website names counted in a group, biggest first. Empty when `name` is not a group.
    pub includes: Vec<String>,
}

/// Answer of `GET /api/v1/history/programs` and `GET /api/v1/history/websites`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NamedUsageList {
    /// The range that was asked for.
    pub range: HistoryRange,
    /// The busiest ones, busiest first.
    pub items: Vec<NamedUsage>,
    /// Bytes downloaded by everything that is not listed (small ones, and addresses with no name).
    pub other_received_bytes: u64,
    /// Bytes uploaded by everything that is not listed.
    pub other_sent_bytes: u64,
    /// What the names read for this list were for, biggest first. Names with no known kind are
    /// left out.
    pub kinds: Vec<KindUsage>,
}

/// Bytes of the names of one kind, such as video or updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KindUsage {
    /// The kind.
    pub category: ServiceCategory,
    /// Bytes downloaded.
    pub received_bytes: u64,
    /// Bytes uploaded.
    pub sent_bytes: u64,
}

/// How long one device was online in each bucket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DevicePresence {
    /// The device's id, as in [`Device::id`].
    pub device_id: i64,
    /// Name to show.
    pub name: String,
    /// What the device probably is.
    pub kind: DeviceKind,
    /// Seconds online over the whole range.
    pub online_seconds: u32,
    /// Seconds online in each bucket of [`DevicePresenceList::starts`].
    pub buckets: Vec<u32>,
}

/// Answer of `GET /api/v1/history/devices`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DevicePresenceList {
    /// The range that was asked for.
    pub range: HistoryRange,
    /// How long one bucket is.
    pub resolution: HistoryResolution,
    /// When each bucket starts, oldest first.
    pub starts: Vec<Timestamp>,
    /// How many seconds of each bucket SpiderRed was running.
    pub watched_seconds: Vec<u32>,
    /// The devices that were online longest, longest first. The router and this PC are left out.
    pub items: Vec<DevicePresence>,
}

/// How often one device asked for names, over a range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceLookups {
    /// The device's id, as in [`Device::id`].
    pub device_id: i64,
    /// Name to show.
    pub name: String,
    /// What the device probably is.
    pub kind: DeviceKind,
    /// How many lookups it made.
    pub lookups: u64,
}

/// Answer of `GET /api/v1/history/lookup-devices`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceLookupList {
    /// The range that was asked for.
    pub range: HistoryRange,
    /// The devices that asked most, most first. The router and this PC are left out.
    pub items: Vec<DeviceLookups>,
    /// How many lookups all devices made, also the ones that cannot be told by device.
    pub total_lookups: u64,
    /// How many seconds of the range the name server was on. Less than the range means the
    /// rest was not measured.
    pub measured_seconds: u64,
}

/// A name that a device asked for, and how often.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NamedLookup {
    /// Website name, or the service that a group of names belongs to.
    pub name: String,
    /// How many lookups.
    pub lookups: u64,
    /// How many of them a rule or a block list answered with "no" (ADR-045).
    pub blocked: u64,
    /// Plain words for the name. For a group this is the service the names belong to.
    pub about: Option<About>,
    /// The names counted in a group, most asked first. Empty when `name` is not a group.
    pub includes: Vec<String>,
}

/// Answer of `GET /api/v1/history/lookups`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NamedLookupList {
    /// The range that was asked for.
    pub range: HistoryRange,
    /// The device the names are for.
    pub device_id: i64,
    /// The names that were asked for most, most first.
    pub items: Vec<NamedLookup>,
    /// Lookups of everything that is not listed.
    pub other_lookups: u64,
}

/// Answer of `GET /api/v1/history/size`: how much room the saved data takes on this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HistorySize {
    /// Bytes of the database that hold data, without the free pages in it. History is nearly
    /// all of it; the devices, rules and settings are small. About, not exact: the file on disk
    /// can be a little bigger.
    pub used_bytes: u64,
}

/// Answer of `GET /api/v1/history/blocked`: how many lookups were answered with "no" over a
/// range, and for which names (ADR-045). Names only: no device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BlockedStats {
    /// The range that was asked for.
    pub range: HistoryRange,
    /// How many lookups a rule or a block list answered with "no".
    pub blocked_lookups: u64,
    /// How many lookups the name server saw, all together.
    pub total_lookups: u64,
    /// How many seconds of the range the name server was on. Less than the range means the
    /// rest was not measured.
    pub measured_seconds: u64,
    /// The names that were blocked most, most first. `lookups` is how often the name was asked
    /// for and `blocked` how often of that it was blocked.
    pub items: Vec<NamedLookup>,
    /// One entry for each bucket of the range, oldest first, like [`UsageHistory::items`]. A
    /// bucket the name server did not listen in has zeros.
    pub buckets: Vec<BlockedBucket>,
}

/// How many lookups the name server saw and blocked in one bucket of time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BlockedBucket {
    /// When the bucket starts.
    pub start: Timestamp,
    /// How many lookups a rule or a block list answered with "no".
    pub blocked: u64,
    /// How many lookups the name server saw, all together.
    pub lookups: u64,
    /// How many seconds of the bucket the name server was on. Zero means it was not measured.
    pub measured_seconds: u32,
}

/// What kind of program or website something is. A guess from the directory, see
/// [`crate::directory`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ServiceCategory {
    /// A web browser.
    Browser,
    /// A part of Windows.
    Windows,
    /// Downloads updates.
    Updates,
    /// Protects the PC.
    Security,
    /// Keeps files online.
    CloudStorage,
    /// Chat, calls and meetings.
    Chat,
    /// Music, films and video.
    Streaming,
    /// Games and game stores.
    Games,
    /// Office and productivity programs.
    Office,
    /// Social networks.
    Social,
    /// Online shops.
    Shopping,
    /// Search and web portals.
    Search,
    /// Shows ads or counts visitors.
    Ads,
    /// A delivery network (CDN).
    Cdn,
    /// Computers that companies rent out.
    Cloud,
    /// Services of device makers.
    Devices,
    /// Tools for people who write software.
    Developer,
    /// Anything else.
    Other,
}

/// Where the words in [`About`] come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AboutSource {
    /// SpiderRed's own directory of common programs and websites.
    Directory,
    /// What the program's file says about itself. SpiderRed has not checked it.
    ProgramFile,
    /// The name is on a block list that is switched on, and the directory does not know it
    /// (ADR-046).
    BlockList,
}

/// A plain-language explanation of a program or a website.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct About {
    /// A name people know, for example "Microsoft Edge Update".
    pub title: String,
    /// What kind of thing it is. `None` when it only describes itself.
    pub category: Option<ServiceCategory>,
    /// One or two short sentences. `None` when the description is all there is.
    pub explanation: Option<String>,
    /// Who makes it, if known.
    pub made_by: Option<String>,
    /// Where these words come from.
    pub source: AboutSource,
}

/// Bytes and measuring time of one scope over a period.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UsageTotals {
    /// Bytes downloaded.
    pub received_bytes: u64,
    /// Bytes uploaded.
    pub sent_bytes: u64,
    /// How many seconds these bytes could be measured.
    pub measured_seconds: u64,
}

/// What was measured over one week of whole days.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WeekTotals {
    /// How many seconds SpiderRed was running.
    pub watched_seconds: u64,
    /// This PC's traffic.
    pub this_pc: UsageTotals,
    /// The whole home's traffic, from the router's counters.
    pub home: UsageTotals,
}

/// How this week compares with the week before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum WeekComparison {
    /// Both weeks were measured. `percent` is how much more (positive) or less (negative) data
    /// this PC used per measured hour.
    Compared {
        /// The change, rounded to a whole percent.
        percent: i32,
    },
    /// The week before is older than the history the user keeps.
    NotKept,
    /// One of the weeks was watched or measured too little to compare.
    TooLittleMeasured,
}

/// The week report behind the "Your week" card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WeekReport {
    /// The start of the first day of the week.
    pub from: Timestamp,
    /// The end of the last day of the week: the start of today.
    pub to: Timestamp,
    /// The seven whole days before today.
    pub this_week: WeekTotals,
    /// The seven days before that. `None` when history is not kept that long.
    pub week_before: Option<WeekTotals>,
    /// What the two weeks say together.
    pub comparison: WeekComparison,
    /// The programs on this PC that used the most data, at most three.
    pub top_programs: Vec<NamedUsage>,
    /// The websites that used the most data, grouped by service, at most three.
    pub top_websites: Vec<NamedUsage>,
    /// Names of devices seen for the first time this week, at most five.
    pub new_devices: Vec<String>,
    /// How many devices were seen for the first time this week.
    pub new_device_count: u32,
}

/// What an insight is about. Lets the UI pick an icon and tests name the rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum InsightKind {
    /// Devices were seen for the first time.
    NewDevices,
    /// This PC used much more data than the week before.
    MoreDataThanUsual,
    /// This PC used much less data than the week before.
    LessDataThanUsual,
    /// One program used most of the data.
    OneProgramUsedMost,
    /// This PC uploaded a lot.
    ManyUploads,
    /// Updates used a lot of data.
    UpdatesUsedALot,
    /// SpiderRed was running for only part of the week.
    PartlyWatched,
    /// Traffic per program cannot be measured.
    PerProgramUnavailable,
    /// Some devices have no name.
    UnnamedDevices,
    /// "Search my network" is off.
    SearchOff,
}

/// Whether an insight says what happened or what the user can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum InsightTone {
    /// Something that happened.
    News,
    /// Something the user can do.
    Tip,
}

/// A page of the app that an insight can point to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum InsightPage {
    /// The Devices page.
    Devices,
    /// The Past view of the Usage page.
    UsagePast,
    /// The Help page.
    Help,
}

/// A link from an insight to a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InsightAction {
    /// What the link says, for example "Open Devices".
    pub label: String,
    /// Where it goes.
    pub page: InsightPage,
}

/// One plain sentence about the network, with a title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Insight {
    /// What it is about.
    pub kind: InsightKind,
    /// News or a tip.
    pub tone: InsightTone,
    /// A short headline.
    pub title: String,
    /// One or two sentences.
    pub body: String,
    /// Where to look next, if anywhere.
    pub action: Option<InsightAction>,
}

/// Answer of `GET /api/v1/insights`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InsightReport {
    /// The week behind the card.
    pub week: WeekReport,
    /// What is worth a look, at most five, most useful first.
    pub items: Vec<Insight>,
}

/// Error body, RFC 9457 `application/problem+json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Problem {
    /// URI reference identifying the problem type.
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: String,
    /// Short, human-readable summary.
    pub title: String,
    /// HTTP status code.
    pub status: u16,
    /// Explanation for the user. Never contains internal details.
    pub detail: String,
}

/// What the DNS sensor is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DnsSensorState {
    /// Switched off.
    Off,
    /// Switched on, but this backend is not the background helper, so it cannot listen.
    NeedsService,
    /// Opening the ports. The first check has not finished.
    Starting,
    /// Listening and passing lookups on.
    Running,
    /// Switched on but not listening. [`DnsSensorStatus::problem`] says why.
    Stopped,
}

/// Why the DNS sensor does not run, or does not work well.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DnsSensorProblem {
    /// Another program holds port 53 on this PC.
    PortInUse,
    /// This PC has no home network address to listen on.
    NoNetwork,
    /// The firewall rules could not be added.
    Firewall,
    /// The ports could not be opened for another reason.
    CannotListen,
    /// This PC has no name server to pass lookups to.
    NoUpstream,
    /// None of the name servers this PC passes lookups to answers.
    UpstreamFailing,
}

/// Facts the health page warns about. Every one is `None` when SpiderRed cannot tell.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DnsSensorChecks {
    /// This PC already uses itself as a name server, which usually means the router hands it
    /// out.
    pub pc_uses_itself: Option<bool>,
    /// Besides itself, this PC's list names another name server, so devices have a backup.
    /// `None` unless [`Self::pc_uses_itself`] is true.
    pub backup_name_server: Option<bool>,
    /// This PC's address comes from the router, so it can change.
    pub address_from_router: Option<bool>,
    /// Windows treats the network as public, where the firewall keeps lookups out.
    pub network_is_public: Option<bool>,
    /// This PC runs on a battery.
    pub has_battery: Option<bool>,
    /// Minutes of idle time on mains power before this PC sleeps. 0 means never.
    pub sleeps_after_minutes: Option<u32>,
    /// This PC has an IPv6 name server. Devices may ask that one and skip this PC.
    pub ipv6_name_server: Option<bool>,
}

/// A device in a short list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceRef {
    /// The device's id, as in [`Device::id`].
    pub id: i64,
    /// Name to show.
    pub name: String,
    /// What the device probably is.
    pub kind: DeviceKind,
}

/// Which devices ask through the DNS sensor, over the last 24 hours.
///
/// The router and this PC are not counted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DnsCoverage {
    /// How many devices are online now.
    pub devices_online: u32,
    /// Online devices that asked.
    pub using: Vec<DeviceRef>,
    /// Online devices that did not ask. They may use another name server, or have not
    /// reconnected since the router was changed.
    pub not_using: Vec<DeviceRef>,
    /// Devices that asked for the name of an encrypted-name-lookup service. They probably ask
    /// it, and not this PC, for most of what they look up.
    pub encrypted_dns: Vec<DeviceRef>,
    /// How many seconds of the last 24 hours the name server was on. Less than a day means a
    /// device may simply not have asked yet.
    pub measured_seconds: u64,
}

/// Answer of `GET /api/v1/lookups`: how the DNS sensor is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DnsSensorStatus {
    /// What it is doing.
    pub state: DnsSensorState,
    /// Why it does not run or does not work well.
    pub problem: Option<DnsSensorProblem>,
    /// The address devices must use as their name server: this PC's address.
    pub address: Option<String>,
    /// The address to set as the backup name server: the router.
    pub backup: Option<String>,
    /// The name servers lookups are passed on to, in the order they are tried.
    pub upstreams: Vec<String>,
    /// The last self-test got an answer: `true` yes, `false` no, `None` not tested yet.
    pub answering: Option<bool>,
    /// When the last self-test ran.
    pub checked_at: Option<Timestamp>,
    /// Lookups passed on in the last hour, from all devices.
    pub lookups_last_hour: u64,
    /// When a device other than this PC last asked.
    pub last_lookup_at: Option<Timestamp>,
    /// Warnings.
    pub checks: DnsSensorChecks,
    /// Which devices ask. Filled in by the route, from the history.
    pub coverage: DnsCoverage,
}

impl Default for DnsSensorStatus {
    fn default() -> Self {
        Self {
            state: DnsSensorState::Off,
            problem: None,
            address: None,
            backup: None,
            upstreams: Vec::new(),
            answering: None,
            checked_at: None,
            lookups_last_hour: 0,
            last_lookup_at: None,
            checks: DnsSensorChecks::default(),
            coverage: DnsCoverage::default(),
        }
    }
}

/// What a rule is about (ADR-030).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum RuleSubject {
    /// A program on this PC, found by its name. Every file that was seen under that name is
    /// covered, so a second copy of the program is blocked too.
    Program {
        /// The file name without `.exe`, in lower case.
        program: String,
    },
    /// Websites, by name. A name covers the website and everything below it.
    Websites {
        /// The names, in lower case. At most 8.
        names: Vec<String>,
        /// The device the rule is for, or `None` for the whole home.
        device_id: Option<i64>,
    },
    /// The whole internet for one device (ADR-034). It works through the home name server, so
    /// it stops what the device asks this PC for, and only that.
    Device {
        /// The device. A device that was combined into another one keeps working: every
        /// address of the combined device is covered.
        device_id: i64,
    },
}

/// What a rule does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RuleAction {
    /// Stop it.
    Block,
    /// Let it through even when a block list or a wider rule would stop it. Websites only.
    Allow,
}

/// Whether a rule is switched on for real.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RuleMode {
    /// The rule acts.
    Enforce,
    /// The rule only counts what it would have done. Nothing is stopped.
    WatchOnly,
}

/// When a rule applies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum RuleTiming {
    /// Until it is removed or switched off.
    Always,
    /// Until a moment in time. After it the rule stays in the list but does nothing.
    Until {
        /// When the rule stops acting.
        until: Timestamp,
    },
    /// On some days of the week, between two times of day, in the time zone of this PC.
    Weekly {
        /// The days as bits, Monday is 1 and Sunday is 64. At least one day.
        days: u8,
        /// Minutes after midnight when the rule starts, 0 to 1439.
        start_minute: u16,
        /// Minutes after midnight when the rule stops, 1 to 1440. A time before the start
        /// means the rule runs over midnight into the next day.
        end_minute: u16,
    },
}

/// One rule that blocks or allows something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Rule {
    /// The rule's id.
    pub id: i64,
    /// What it is about.
    pub subject: RuleSubject,
    /// What it does.
    pub action: RuleAction,
    /// Whether it acts or only watches.
    pub mode: RuleMode,
    /// When it applies.
    pub timing: RuleTiming,
    /// The rule is switched on. A rule that is off stays in the list.
    pub enabled: bool,
    /// The rule applies right now: it is switched on and its timing says so. A pause is not
    /// part of this, see [`BlockingStatus::state`].
    pub in_effect: bool,
    /// When the rule was made.
    pub created_at: Timestamp,
    /// How many name lookups the rule blocked since it was made. Zero for a rule about a
    /// program.
    pub blocked_lookups: u64,
    /// How many lookups the rule would have blocked while it only watched. Zero for a rule
    /// about a program.
    pub would_block_lookups: u64,
}

/// Answer of `GET /api/v1/rules`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RuleList {
    /// The rules, newest first.
    pub items: Vec<Rule>,
}

/// Body of `POST /api/v1/rules`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct CreateRuleRequest {
    /// What the rule is about.
    pub subject: RuleSubject,
    /// What it does.
    pub action: RuleAction,
    /// Whether it acts or only watches.
    pub mode: RuleMode,
    /// When it applies.
    pub timing: RuleTiming,
}

/// Body of `PATCH /api/v1/rules/{id}`. Only the fields you send change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct UpdateRuleRequest {
    /// Switch the rule on or off.
    pub enabled: Option<bool>,
    /// Make the rule act, or only watch.
    pub mode: Option<RuleMode>,
    /// Change when the rule applies.
    pub timing: Option<RuleTiming>,
}

/// The query of `GET /api/v1/rules/preview`: a program, website names and maybe a device, or a
/// device alone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RulePreviewQuery {
    /// The program, as in [`RuleSubject::Program`].
    pub program: Option<String>,
    /// Website names separated by commas, as in [`RuleSubject::Websites`].
    pub names: Option<String>,
    /// The device the websites are for, or the device to block when no names come with it.
    pub device_id: Option<i64>,
}

/// Query of `GET /api/v1/rules/check`: the name to check, and for which device.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NameCheckQuery {
    /// A website name, or the address of a page that has one.
    pub name: String,
    /// The device that would ask. Without it the check is for a device that has no rule of its
    /// own: only rules for the whole home and the block lists count.
    pub device_id: Option<i64>,
}

/// Answer of `GET /api/v1/rules/preview`: what a rule would have touched in the last 7 days,
/// from the history SpiderRed already has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RulePreview {
    /// Bytes the program moved. `None` for a rule about websites.
    pub bytes_last_week: Option<u64>,
    /// How often devices asked for the names. `None` for a rule about a program, and `None`
    /// when the home name server was not listening during that week, so SpiderRed cannot say.
    pub lookups_last_week: Option<u64>,
    /// On how many of those days it moved data, or was asked for.
    pub days_seen: u32,
}

/// What happens to a lookup of a name right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum NameOutcome {
    /// A rule or a block list answers it with "no".
    Blocked,
    /// A rule or a list that only watches would block it. Nothing is stopped.
    Watched,
    /// A rule says this name is always allowed.
    Allowed,
    /// A rule or a list has the name, but SpiderRed never blocks it, because Windows or
    /// SpiderRed needs it.
    Spared,
    /// Nothing blocks it.
    Open,
}

/// Answer of `GET /api/v1/rules/check`: what the rules and block lists do with a name, and which
/// one decides (ADR-045).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NameCheck {
    /// The name that was checked, cleaned up: lower case, without `https://` or a path.
    pub name: String,
    /// What happens to a lookup of it.
    pub outcome: NameOutcome,
    /// The rule that decides, if a rule does.
    pub rule_id: Option<i64>,
    /// The block list that decides, if a list does.
    pub list_id: Option<String>,
}

/// What blocking is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BlockingState {
    /// Blocking needs the background helper, and this backend is not it.
    NeedsService,
    /// Blocking works. Rules act when they apply.
    On,
    /// Paused. Rules do nothing until it is switched on again.
    Paused,
    /// Blocking is on but Windows did not take the blocks. Nothing is blocked, and SpiderRed
    /// tries again.
    NotWorking,
}

/// Why blocking is paused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PauseReason {
    /// Somebody paused it.
    User,
    /// The helper stopped without warning twice in a short time, so it started paused.
    Crashes,
}

/// Answer of `GET /api/v1/blocking`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BlockingStatus {
    /// What blocking is doing.
    pub state: BlockingState,
    /// The program that asked may change rules, pause and undo. Only a Windows administrator
    /// may. Everybody else can read.
    pub can_change: bool,
    /// When a pause ends. `None` while paused means until somebody switches blocking on.
    pub paused_until: Option<Timestamp>,
    /// Why it is paused.
    pub pause_reason: Option<PauseReason>,
    /// How many programs are blocked right now.
    pub blocked_programs: u32,
    /// How many devices are blocked right now, through the home name server.
    pub blocked_devices: u32,
    /// Rules about websites or devices, or block lists, are switched on, but the home name server
    /// does not run, so they stop nothing yet.
    pub name_rules_waiting: bool,
    /// The id of the newest change that can be undone, if there is one.
    pub last_change_id: Option<i64>,
}

/// How long to pause blocking, or to stop pausing it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PauseChoice {
    /// For 15 minutes.
    FifteenMinutes,
    /// For one hour.
    OneHour,
    /// Until somebody switches blocking on again.
    UntilResumed,
    /// End the pause now.
    Resume,
}

/// Body of `PATCH /api/v1/blocking`. Only the fields you send change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct UpdateBlockingRequest {
    /// Pause blocking, or end the pause.
    pub pause: Option<PauseChoice>,
}

/// One entry of the list of recent changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Change {
    /// The change's id.
    pub id: i64,
    /// When it happened.
    pub at: Timestamp,
    /// What changed, in plain words.
    pub text: String,
    /// It is the newest change that can still be undone.
    pub can_undo: bool,
}

/// Answer of `GET /api/v1/changes`: the last changes, newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChangeList {
    /// The changes.
    pub items: Vec<Change>,
}

/// How a block list's copy is doing (ADR-033). Whether the list is switched on is a separate
/// field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BlockListState {
    /// No copy came yet. The desktop app downloads one, so this can take a few minutes.
    WaitingForDownload,
    /// A copy came in the last 30 days.
    Ready,
    /// The copy is older than 30 days. It is still used, but a newer one is due.
    Old,
}

/// One block list of the fixed catalog and what a person chose for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BlockList {
    /// The list's id, for example `stevenblack`.
    pub id: String,
    /// The name people see.
    pub title: String,
    /// What the list is for, in plain words.
    pub description: String,
    /// The page of the people who make the list.
    pub homepage: String,
    /// The license of the list, for example `MIT` or `GPL-3.0`.
    pub license: String,
    /// Something to know about the license. Empty when there is nothing to add.
    pub license_note: String,
    /// The list is switched on.
    pub enabled: bool,
    /// The list only counts what it would have blocked.
    pub watch_only: bool,
    /// How the copy is doing.
    pub state: BlockListState,
    /// When the copy that is kept arrived. `None` before the first one.
    pub updated_at: Option<Timestamp>,
    /// How many websites the copy blocks.
    pub name_count: u64,
    /// How many websites the copy lets through even when another list blocks them.
    pub exception_count: u64,
    /// How many lookups the list blocked since it was first used.
    pub blocked_lookups: u64,
    /// How many lookups it would have blocked while it only watched.
    pub would_block_lookups: u64,
}

/// Answer of `GET /api/v1/block-lists`: every list of the catalog, in a fixed order, and how
/// the download of their copies is going.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BlockListList {
    /// The lists.
    pub items: Vec<BlockList>,
    /// What the service is doing about the copies.
    pub refresh: BlockListRefresh,
}

/// Body of `POST /api/v1/block-lists/refresh`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct RefreshBlockListsRequest {
    /// Download every list that is switched on again. Without it, only the lists that have no
    /// copy yet or whose copy is a week old.
    #[serde(default)]
    pub force: bool,
}

/// Body of `PATCH /api/v1/block-lists/{id}`. Only the fields you send change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct UpdateBlockListRequest {
    /// Switch the list on or off.
    pub enabled: Option<bool>,
    /// Make the list act, or only watch.
    pub watch_only: Option<bool>,
}

/// One thing that did not work when the service updated the block lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BlockListProblem {
    /// The list it is about. `None` when it is about all lists.
    pub id: Option<String>,
    /// What to tell the person, in plain words.
    pub message: String,
}

/// What the service is doing about the copies of the block lists.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BlockListRefresh {
    /// A download is running now.
    pub working: bool,
    /// When the service last looked at the lists. `None` when it has not since it started.
    pub last_looked_at: Option<Timestamp>,
    /// What did not work at the last look. Empty when everything did.
    pub problems: Vec<BlockListProblem>,
}

/// Which kind of router SpiderRed can read the list of devices from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ConnectorKind {
    /// Halny routers and ONTs (REST API v2), such as the HL-4BX3V-F.
    Halny,
}

/// How the router connector is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RouterState {
    /// Nobody connected one.
    NotConnected,
    /// SpiderRed read the router's list of devices lately.
    Working,
    /// The router did not answer.
    Unreachable,
    /// The router refused the user name or the password. SpiderRed does not try again until
    /// somebody connects again, so the router does not lock the account.
    WrongPassword,
    /// The router at this network is not the one that was connected. Nothing is sent to it.
    OtherRouter,
    /// The router answered with something SpiderRed cannot read.
    NotWorking,
    /// Windows cannot open the password that was saved, so nothing is asked. The router has not
    /// said no. Connecting again saves the password anew.
    SecretUnreadable,
    /// Connecting a router needs the background helper.
    NeedsService,
}

/// Answer of `GET /api/v1/router`. It never holds the password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RouterStatus {
    /// Who made the router, from its hardware address. `None` when SpiderRed cannot tell.
    pub maker: Option<String>,
    /// The kind of connector that probably fits this router.
    pub suggested: Option<ConnectorKind>,
    /// The connector that is connected.
    pub connector: Option<ConnectorKind>,
    /// How it is doing.
    pub state: RouterState,
    /// When the router's list was last read.
    pub last_read_at: Option<Timestamp>,
    /// How many devices the router listed the last time.
    pub device_count: u32,
    /// The usual user name of the suggested connector, to fill in. Only while no router is
    /// connected, or the connected one said no.
    pub user_hint: Option<String>,
    /// The password that this make of router usually has, worked out from its hardware address,
    /// to fill in. It is a guess from the maker's public documents, not a secret. Only while no
    /// router is connected, or the connected one said no: once a router works, the answer holds
    /// nothing that could be the password.
    pub password_hint: Option<String>,
    /// The sender may connect and forget a router. Only a Windows administrator may.
    pub can_change: bool,
}

/// Body of `POST /api/v1/router/connect`. The password is written once and never read back.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ConnectRouterRequest {
    /// The kind of router.
    pub connector: ConnectorKind,
    /// The user name of the router's API.
    pub user: String,
    /// The password of the router's API.
    pub password: String,
}

impl std::fmt::Debug for ConnectRouterRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectRouterRequest")
            .field("connector", &self.connector)
            .field("user", &self.user)
            .field("password", &"…")
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn does_not_print_the_token_of_a_desktop_connection() {
        let connection = DesktopConnection {
            base_url: "http://127.0.0.1:1".to_owned(),
            token: "secret-token".to_owned(),
        };

        let text = format!("{connection:?}");

        assert!(text.contains("http://127.0.0.1:1"), "{text}");
        assert!(!text.contains("secret-token"), "{text}");
    }

    #[test]
    fn update_request_accepts_string_and_null() {
        let named: UpdateDeviceRequest = serde_json::from_str(r#"{"name":"TV"}"#).expect("valid");
        assert_eq!(named.name.as_deref(), Some("TV"));
        let cleared: UpdateDeviceRequest = serde_json::from_str(r#"{"name":null}"#).expect("valid");
        assert_eq!(cleared.name, None);
    }

    #[test]
    fn update_request_rejects_missing_name_and_unknown_fields() {
        assert!(serde_json::from_str::<UpdateDeviceRequest>("{}").is_err());
        assert!(serde_json::from_str::<UpdateDeviceRequest>(r#"{"name":"a","mac":"x"}"#).is_err());
    }

    #[test]
    fn settings_request_accepts_empty_body_and_a_flag() {
        let empty: UpdateSettingsRequest = serde_json::from_str("{}").expect("valid");
        assert_eq!(empty.discovery_enabled, None);
        let on: UpdateSettingsRequest =
            serde_json::from_str(r#"{"discoveryEnabled":true}"#).expect("valid");
        assert_eq!(on.discovery_enabled, Some(true));
    }

    #[test]
    fn settings_request_rejects_unknown_fields_and_wrong_types() {
        assert!(serde_json::from_str::<UpdateSettingsRequest>(r#"{"other":1}"#).is_err());
        assert!(
            serde_json::from_str::<UpdateSettingsRequest>(r#"{"discoveryEnabled":"yes"}"#).is_err()
        );
    }

    #[test]
    fn settings_search_off_and_alerts_on_by_default_and_use_camel_case() {
        let json = serde_json::to_value(Settings::default()).expect("serializable");
        assert_eq!(json["discoveryEnabled"], false);
        assert_eq!(json["notifyNewDevices"], true);
    }

    #[test]
    fn settings_request_accepts_the_alert_flag_on_its_own() {
        let request: UpdateSettingsRequest =
            serde_json::from_str(r#"{"notifyNewDevices":false}"#).expect("valid");
        assert_eq!(request.notify_new_devices, Some(false));
        assert_eq!(request.discovery_enabled, None);
    }

    #[test]
    fn settings_keep_history_for_a_month_by_default() {
        let json = serde_json::to_value(Settings::default()).expect("serializable");
        assert_eq!(json["historyDays"], 30);
        let request: UpdateSettingsRequest =
            serde_json::from_str(r#"{"historyDays":90}"#).expect("valid");
        assert_eq!(request.history_days, Some(90));
        assert!(HISTORY_DAYS_CHOICES.contains(&DEFAULT_HISTORY_DAYS));
    }

    #[test]
    fn settings_do_not_send_a_weekly_summary_until_asked() {
        let json = serde_json::to_value(Settings::default()).expect("serializable");
        assert_eq!(json["weeklyDigest"], false);
        assert_eq!(json["dnsSensor"], false);
        let request: UpdateSettingsRequest =
            serde_json::from_str(r#"{"weeklyDigest":true}"#).expect("valid");
        assert_eq!(request.weekly_digest, Some(true));
        assert_eq!(request.history_days, None);
    }

    #[test]
    fn update_status_names_its_state_in_one_field() {
        let status = UpdateStatus {
            current_version: "0.1.0".to_owned(),
            phase: UpdatePhase::Available {
                version: "0.2.0".to_owned(),
                notes: String::new(),
            },
        };
        let json = serde_json::to_value(&status).expect("serializable");
        assert_eq!(json["currentVersion"], "0.1.0");
        assert_eq!(json["phase"]["state"], "available");
        assert_eq!(json["phase"]["version"], "0.2.0");
        let looked = serde_json::to_value(UpdatePhase::UpToDate {
            checked_at: Timestamp::UNIX_EPOCH,
        })
        .expect("serializable");
        assert_eq!(looked["checkedAt"], "1970-01-01T00:00:00Z");
        let idle = serde_json::to_value(UpdatePhase::NotChecked).expect("serializable");
        assert_eq!(idle, serde_json::json!({ "state": "notChecked" }));
    }

    #[test]
    fn settings_look_for_new_versions_until_told_not_to() {
        let json = serde_json::to_value(Settings::default()).expect("serializable");
        assert_eq!(json["checkUpdates"], true);
        let request: UpdateSettingsRequest =
            serde_json::from_str(r#"{"checkUpdates":false}"#).expect("valid");
        assert_eq!(request.check_updates, Some(false));
        assert_eq!(request.dns_sensor, None);
    }

    #[test]
    fn history_ranges_have_names_resolutions_and_sizes() {
        assert_eq!(HistoryRange::parse("week"), Some(HistoryRange::Week));
        assert_eq!(HistoryRange::parse("Week"), None);
        assert_eq!(HistoryRange::parse(""), None);
        assert_eq!(HistoryRange::Hour.resolution(), HistoryResolution::Minute);
        assert_eq!(HistoryRange::Week.resolution(), HistoryResolution::Hour);
        assert_eq!(HistoryRange::Year.buckets(), 365);
        let json = serde_json::to_value(HistoryRange::Month).expect("serializable");
        assert_eq!(json, "month");
    }

    #[test]
    fn merge_request_needs_the_other_id_and_nothing_else() {
        let request: MergeDeviceRequest = serde_json::from_str(r#"{"otherId":7}"#).expect("valid");
        assert_eq!(request.other_id, 7);
        assert!(serde_json::from_str::<MergeDeviceRequest>("{}").is_err());
        assert!(serde_json::from_str::<MergeDeviceRequest>(r#"{"otherId":"7"}"#).is_err());
        assert!(serde_json::from_str::<MergeDeviceRequest>(r#"{"otherId":7,"x":1}"#).is_err());
    }

    #[test]
    fn problem_serializes_type_key() {
        let problem = Problem {
            kind: "about:blank".into(),
            title: "Not found".into(),
            status: 404,
            detail: "No such device.".into(),
        };
        let json = serde_json::to_value(&problem).expect("serializable");
        assert_eq!(json["type"], "about:blank");
        assert_eq!(json["status"], 404);
    }

    #[test]
    fn device_uses_camel_case_and_rfc3339() {
        let device = Device {
            id: 1,
            mac: "aa:bb:cc:dd:ee:ff".into(),
            other_macs: vec![],
            name: "Your router".into(),
            user_name: None,
            discovered_name: None,
            model: None,
            vendor: None,
            kind: DeviceKind::Router,
            is_router: true,
            is_this_pc: false,
            uses_private_address: false,
            online: true,
            ips: vec!["192.168.1.1".into()],
            first_seen: Timestamp::from_millisecond(0).expect("valid"),
            last_seen: Timestamp::from_millisecond(1_000).expect("valid"),
            link: None,
        };
        let json = serde_json::to_value(&device).expect("serializable");
        assert_eq!(json["isRouter"], true);
        assert_eq!(json["firstSeen"], "1970-01-01T00:00:00Z");
        assert_eq!(json["lastSeen"], "1970-01-01T00:00:01Z");
    }
}
