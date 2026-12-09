# Decisions (ADRs)

Architecture Decision Records. One entry per decision. Append only: to change a decision, add a new ADR that supersedes the old one and mark the old one `Superseded by ADR-NNN`.

Format: **Status** · **Context** · **Decision** · **Consequences**.

---

## ADR-001: Rust backend, React frontend, bun for the web toolchain

**Status:** Accepted (2026-12-01)

**Context.** The app needs low-level Windows APIs, low resource use and long-running reliability, plus a modern, accessible UI.

**Decision.** Backend in Rust (edition 2024, pinned toolchain). Frontend in React 19 + TypeScript (Vite, TanStack Router and Query, Tailwind v4, shadcn/ui). Bun is the package manager and script runner; root `package.json` scripts are the task runner (no `just`/`make`).

**Consequences.** Two toolchains. One command (`bun run check`) verifies both.

---

## ADR-002: Tauri v2 shell, with the backend reachable over HTTP + SSE on 127.0.0.1

**Status:** Accepted (2026-12-01). Amended by ADR-020: the backend runs as a Windows Service when it is installed, and inside the app otherwise.

**Context.** Users want a normal desktop app. Later the backend must run as a Windows Service (to read ETW with admin rights) while the UI stays unprivileged.

**Decision.** The UI is a Tauri v2 app. The backend (`spiderred-server`, axum) exposes JSON over HTTP plus Server-Sent Events on loopback. In M0 it runs inside the Tauri process on a random port that the UI obtains through a Tauri command. A separate console binary (`spiderred-service`) runs the same server on a fixed port for browser development and tests, and becomes the Windows Service in M2. The React app does not change when the backend moves.

**Consequences.** One API for all clients, browser-based dev with hot reload, no Tauri-specific IPC for data. Requires `Host`/`Origin` validation (see ADR-010).

---

## ADR-003: OS APIs only, no packet capture

**Status:** Accepted (2026-12-01)

**Context.** Npcap is a kernel NDIS filter driver plus libpcap: raw frames, injection, monitor mode. It has no process attribution, and its free license allows 5 installs and no redistribution (OEM is about 60–80k USD). Windows APIs give programs (IP Helper), bytes and domains (ETW) without it.

**Decision.** Use operating-system APIs only. Packet capture (pktmon or Npcap) is in the parking lot and needs a new ADR before any capture code is written.

**Consequences.** No driver install, no license trouble. We cannot see SNI or other devices' unicast traffic. Accepted.

---

## ADR-004: English only

**Status:** Accepted (2026-12-01)

**Decision.** UI text, documentation, code and commit messages are English. No i18n library.

**Consequences.** Simpler code and copy. If localisation is wanted later, supersede this ADR; keep user-facing strings in one place per feature to make that cheap.

---

## ADR-005: License MIT OR Apache-2.0

**Status:** Accepted (2026-12-01)

**Decision.** Dual license `MIT OR Apache-2.0`, the Rust ecosystem default. Files `LICENSE-MIT` and `LICENSE-APACHE`. Dependencies must pass `cargo-deny` (see `deny.toml` and CLAUDE.md).

---

## ADR-006: SQLite via rusqlite (bundled), embedded migrations

**Status:** Accepted (2026-12-01)

**Decision.** `rusqlite` with the `bundled` feature, `rusqlite_migration` with SQL files embedded in the binary. WAL mode, `foreign_keys=ON`, `busy_timeout=5000`, `STRICT` tables. Migrations are append-only. Access from async code goes through `spawn_blocking`.

**Consequences.** No system SQLite dependency. A synchronous API wrapped at the edge.

---

## ADR-007: Wire types are generated from Rust with ts-rs

**Status:** Accepted (2026-12-01)

**Decision.** Every API type is defined once in `spiderred-core::api` with `#[derive(Serialize, TS)]`. TypeScript files are generated into `web/src/api/generated/` (`bun run gen:types`) and checked in. CI fails if regeneration changes anything. Never hand-write API types in TypeScript.

---

## ADR-008: SSE is an invalidation channel, REST is the source of truth

**Status:** Accepted (2026-12-01)

**Decision.** `GET /api/v1/events` emits small events named `<resource>.changed` (network, devices, connections). The UI reacts by invalidating the matching TanStack Query keys and refetching through REST. Events carry no data.

**Consequences.** No sync logic, no missed-event repair: a reconnect simply refetches.

---

## ADR-009: Device identity is the MAC address

**Status:** Accepted (2026-12-01)

**Decision.** A device is keyed by its lowercase MAC (`aa:bb:cc:dd:ee:ff`). IPv4 and IPv6 neighbors with the same MAC are one device. Addresses with the locally-administered bit set (`mac[0] & 0x02`) are flagged "private address" in the UI. Merging devices that rotate private MACs is M1.

---

## ADR-010: No API token in M0; mandatory before anything elevated

**Status:** Accepted (2026-12-01). The "no token" part is superseded by ADR-019; the loopback, `Host` and `Origin` checks still apply.

**Context.** In M0 the API only exposes what any local process can already read through IP Helper, and the server runs as the user.

**Decision.** M0 protects the API by binding to loopback only and validating `Host` (must be `127.0.0.1:<port>` or `localhost:<port>`, against DNS rebinding) and `Origin` (allowlist: `http://tauri.localhost`, plus `http://localhost:5173` in debug builds). No token. Before the backend runs elevated (M2), a token scheme gets its own ADR and is mandatory.

---

## ADR-011: New listeners and outbound calls need an ADR

**Status:** Accepted (2026-12-01). Amended by ADR-027: the DNS sensor listens on the PC's LAN address and passes lookups to this PC's own name servers, and by ADR-028: the desktop app may look for a new version once a day.

**Decision.** The app listens only on `127.0.0.1` and makes no outbound network calls (no telemetry, no update ping, no online lookups) until an ADR approves a specific one. The updater (M6) will need one.

---

## ADR-012: Windows FFI is confined to one crate

**Status:** Accepted (2026-12-01)

**Decision.** `unsafe` and the `windows` crate live only in `spiderred-winnet/src/ffi/`. Each `unsafe` block carries a `// SAFETY:` comment. Every other crate uses `#![forbid(unsafe_code)]`. `spiderred-server` receives the OS layer as a `Host` (ADR-020) and never imports `spiderred-winnet`.

---

## ADR-013: Time with `jiff`, not `chrono`

**Status:** Accepted (2026-12-01)

**Context.** `cargo deny` flags `chrono` as unmaintained (RUSTSEC-2026-0543, no safe upgrade). `ts-rs` can export `jiff` types to TypeScript.

**Decision.** Use `jiff::Timestamp` for instants in code. SQLite stores integer Unix milliseconds. The wire format is RFC 3339 (`jiff` serde default). `chrono` is not in the dependency tree; keep it that way (`cargo tree -i chrono` must find nothing).

---

## ADR-014: Per-user installer; autostart is opt-in and set by the installer

**Status:** Accepted (2026-12-02). The per-user part is superseded by ADR-020 (the installer is per-machine and installs a service). The autostart checkbox still applies.

**Context.** Users need a normal installer, a desktop icon and an optional "start with Windows". The backend currently runs as the user (ADR-002), so nothing needs administrator rights.

**Decision.** Ship a Tauri NSIS installer in per-user mode (no administrator prompt, installs under `%LOCALAPPDATA%`). It bundles the WebView2 bootstrapper so installing needs no internet. The wizard's finish page offers the desktop shortcut. A custom hook (`apps/desktop/windows/hooks.nsh`) adds a third checkbox to the wizard's last page, "Start SpiderRed when I sign in to Windows" (unchecked on a first install, checked if autostart is already on). Ticking it writes a per-user `Run` entry that starts the app with `--minimized` (tray only); unticking removes it. Silent and passive installs skip the page, so they never add autostart. The uninstaller removes the entry. Moving to a Windows Service (M2) will need a new ADR for per-machine installation.

**Consequences.** The installer is unsigned until M6, so Windows SmartScreen will warn. A later in-app "start with Windows" setting is not built yet.

---

## ADR-015: LAN-only active discovery

**Status:** Accepted (2026-12-02). ADR-027 adds a listener that is not discovery; the limits here still apply to discovery.

**Context.** The neighbor table only lists devices this PC talked to recently, so the Devices page is incomplete. M1 needs active discovery: asking the network who is there. ADR-011 and ground rule 6 require an ADR before any new outbound network traffic.

**Decision.** Active discovery is allowed under these limits.

- **Destinations.** Only addresses inside the primary adapter's private IPv4 subnet, the link-local multicast groups for mDNS (`224.0.0.251`, `ff02::fb`) and SSDP (`239.255.255.250`), the subnet broadcast address (NetBIOS), the router, and DNS servers that are inside the LAN. The code checks `ip_scope(..) == IpScope::Lan` before every send. Internet addresses are never contacted.
- **Methods.** Each lands in its own M1 slice: ARP requests through `SendARP`; mDNS, SSDP and NetBIOS name queries; reverse DNS (PTR) lookups only to LAN DNS servers (skipped when the PC uses a public resolver); UPnP IGD requests to the router.
- **Sockets.** UDP only, on ephemeral ports, bound for the length of one query window and then closed. No permanent listener beyond `127.0.0.1`, and nothing accepts TCP connections.
- **Rate limits.** At most 8 probes in flight, at least 20 ms between probes, at most 1024 addresses per sweep (a subnet larger than /22 is swept only in this PC's own /24, and the Settings page says so), one sweep every 5 minutes. The limit is on what a sweep asks. "Own subnet" means the whole subnet everywhere else: replies, TCP exchanges (ADR-017), who may ask the home name server and the router, which may be outside the swept /24.
- **One switch.** All active discovery sits behind one setting, "Search my network" (Settings page). It was off by default; ADR-039 turns it on for a new install.
- **Home network only (added 2026-12-09).** A sweep runs only where the default gateway's hardware address is the remembered one (table `home_network`). The first network a sweep runs on is remembered without asking: the welcome says SpiderRed is for your own network. On another router nothing is swept, the traffic counters of the old router are dropped, and the Devices and Settings pages say so with a button, "This is my network" (`POST /api/v1/network/home`), that replaces the remembered router. Open to every user, like the switch. If the gateway does not answer while a home is remembered, nothing is swept that time. The gateway is asked once per sweep, outside the probe limits. The notice clears when this PC changes network and is set again by the next sweep, so after a move it can lag by up to one sweep interval.
- **Data.** Metadata only (addresses, names). Nothing leaves the LAN. ADR-011 still applies to everything else.

**Consequences.** A /24 sweep sends about 254 small ARP packets every 5 minutes. Some security suites may log it. Devices that ignore ARP stay unseen. Any new discovery method or destination class needs a new ADR or an amendment to this one.

---

## ADR-016: Work directly on main

**Status:** Accepted (2026-12-02)

**Context.** SpiderRed has one developer. Short-lived branches (the earlier rule in CLAUDE.md) added merge steps and no review. CI already runs on every push to `main`, so a bad commit is caught there too.

**Decision.** Commit directly to `main`. A commit is made only when `bun run check` passes locally, and it holds one logical change. No feature branches. Pushing is a separate, explicit step.

**Consequences.** `main` can be rolled back with `git revert`. If more people join or a review step is wanted, a new ADR supersedes this one.

---

## ADR-017: LAN HTTP for UPnP

**Status:** Accepted (2026-12-02)

**Context.** ADR-015 allows UDP only. Devices that answer an SSDP search do not describe themselves in the answer: they give a web address (`LOCATION`) of an XML file with their name, maker and model. The router's UPnP service also needs a small web request to report how many bytes crossed the internet link. Both need HTTP over TCP. Ground rule 6 requires an ADR before any new outbound network call.

**Decision.** "Search my network" may open short outbound HTTP/1.1 connections under these limits. This amends ADR-015, which keeps applying to everything else.

- **Destinations.** Only (a) the `LOCATION` address of a device that answered the SSDP search, when the host in the address is the same address that answered and is another device in this PC's own private subnet, and (b) the router's own UPnP control address, when its host is the default gateway. The host must be an IPv4 literal, so no name lookup ever happens. The scheme must be `http`.
- **Requests.** `GET` for a description. For the router: `POST` of the standard UPnP "get total bytes received/sent" call. Nothing else, and nothing is ever changed on a device.
- **Limits.** No redirects. At most 64 KB read from any answer. 3 seconds for a whole exchange. At most 4 exchanges at once. A description is kept for 1 hour per address (10 minutes after a failure), so a device is asked about once an hour, not every search.
- **Sockets.** Outgoing connections only. Nothing accepts connections. Each connection closes after its answer.
- **One switch.** Same setting as ADR-015: "Search my network", off by default.
- **Data.** The name, maker, model and device type from the description, and (router only) two byte counters. Nothing leaves the LAN.

**Consequences.** A device with a malicious description can only fill its own name field (cleaned and limited to 64 characters), because the address is checked before the connection and the answer is parsed with fixed limits. Some devices answer slowly or never. Those cost one 3-second wait, at most 4 at a time. The router's byte counters are 32-bit on many routers and a restart looks like a wrap-around, so a drop from the top half of the range counts as a wrap only when the speed it implies is at most four times the last speed plus 50 Mbit/s, and never more than 10 Gbit/s. The uptime of the WAN connection (`GetStatusInfo`) would be a sturdier signal, but it could not be tried against a real router, so the check is a pure rule that is tested without one.

---

## ADR-018: Bundled IEEE OUI list (MA-L)

**Status:** Accepted (2026-12-02)

**Context.** The first three bytes of a hardware address say who made the network chip. Showing "Made by Samsung" helps people recognise a device. The roadmap requires a bundled list whose license has been checked (M1). The IEEE Registration Authority publishes the registry as `oui.csv`.

**Decision.**

- **Data.** Bundle the IEEE **MA-L** (24-bit) assignments only, as `crates/core/data/oui.tsv`, read at build time with `include_str!`. The larger MA-M and MA-S blocks are left out: they are rare in home devices and would triple the size.
- **License.** IEEE asserts no copyright over the registry and sets no limit on its distribution. Debian packages it in `ieee-data` as public domain. The file header says where it came from, and the README credits the IEEE.
- **Refresh.** `bun run data:oui` downloads the file again. It is a developer command, run by hand. The app never downloads anything (ground rule 6). Refresh before a release.
- **Use.** Only for display and for guessing the kind of device. Addresses with the "locally administered" bit (private addresses) and group addresses get no maker, because the bytes are random and a match would be wrong.
- **Names.** The IEEE name is shortened for display ("Samsung Electronics Co.,Ltd" becomes "Samsung"), and the raw name is never shown as a fact about the device model.

**Consequences.** The binary grows by about 2 MB. A vendor is a hint, not a promise: a router maker's chip can sit in a device from another brand, and the UI says "Made by" about the network chip's maker. The list gets old, so a refresh belongs in the release checklist.

---

## ADR-019: Local API token

**Status:** Accepted (2026-12-02). Supersedes the "no token" part of ADR-010. Amended by ADR-029 (the desktop app checks who listens before it sends the token).

**Context.** ADR-010 made a token mandatory before the backend runs elevated. M2 moves the backend into a Windows Service running as LocalSystem (ADR-020), and it will read per-program traffic. Without a token, any web page that can reach `127.0.0.1` through a browser bug, and any other account on the PC, could read it.

**Decision.**

- **Token.** 256 random bits from the operating system (`getrandom`), written as 64 hex characters. A new one is made every time a backend starts. It is never stored in the database, never logged and never put in a URL.
- **Header.** Every `/api/v1` request needs `Authorization: Bearer <token>`. The CORS preflight (`OPTIONS`) is exempt, because browsers send it without credentials. A missing or wrong token gets `401` with a problem+json body. The check compares in constant time.
- **Layers, outside in.** `Host`/`Origin` guard (ADR-010) → CORS → token → routes.
- **Live updates.** `EventSource` cannot send headers, and a token in the query string would end up in logs and history. The UI reads the event stream with `fetch` instead and parses the server-sent events itself. The wire format does not change (ADR-008).
- **Handing the token over.** The desktop app that starts its own backend keeps the token in memory and gives it to the UI through a Tauri command (`api_connection`). A backend that runs without the desktop app (the console service, later the Windows Service) writes `endpoint.json` with the port and the token. In ADR-020 that file's permissions decide who may read it. The Vite dev server reads it on every proxied request and adds the header.

**Consequences.**

- **What it stops.** Web pages (together with the `Host`/`Origin` checks), other Windows accounts when the file permissions say so, and remote sessions.
- **What it does not stop.** A program that runs as the signed-in user can read the token or the process memory. That is accepted: such a program can already read everything the app shows through the same Windows APIs. This is stated in the docs.
- Every client sends the header, including tests. A new client needs the token from the same place.

---

## ADR-020: The backend runs as a Windows Service

**Status:** Accepted (2026-12-02). Supersedes the per-user installer of ADR-014 and amends ADR-002 (the backend no longer always runs inside the desktop app). Amended by ADR-029 (the data folder and the service are checked before they are trusted). The data folder and the log are now inside the install folder (ADR-037).

**Context.** Bytes per program and the websites a program talks to come from Event Tracing for Windows (ETW, M2). Starting a trace session needs administrator rights. Asking for them every time the window opens is wrong for a tray app, and running the whole window elevated is worse. A Windows Service starts with Windows, runs without a window, and can hold the rights the trace needs. ADR-019 supplies the token that keeps other programs from using it.

**Decision.**

- **The service.** `SpiderRed` runs `spiderred-service.exe service` as `LocalSystem`. It starts automatically, restarts after a crash (after 5, 15 and 60 seconds, counted from a clean day), and keeps only the privileges it needs (`SeChangeNotifyPrivilege`), with the others removed from its token. It has no window and no console.
- **Data.** `%ProgramData%\SpiderRed\` holds the database, the logs and `endpoint.json`. The folder is readable by `SYSTEM` and Administrators only, so other users cannot read the database.
- **Finding it.** The service listens on a random loopback port (ADR-011 still holds: nothing but `127.0.0.1`). It writes `endpoint.json` (port and token, ADR-019) with a permission list that lets interactive users read that one file. The token is new on every start.
- **Alerts.** A service runs in session 0 and cannot show notifications. Alerts about new devices are kept in a short list behind `GET /api/v1/alerts?after=<id>`, and the desktop app polls it and shows the notification itself.
- **The desktop app.** At start it looks for the service: it reads `endpoint.json` and asks `GET /api/v1/health` with the token. If that answers, it uses the service. If the service is installed but does not answer, the app does not start a backend of its own: it tells the window (`helper_status`), which shows "the background helper is not running", and it looks again on every request, so it returns to the same data when the service is back (amended 2026-12-09; before, three tries over 4 s were followed by a second backend with its own database that was never left). Only when the service is not installed does the app start the backend inside its own process (fail open: the app works without the service, only the data that needs ETW is missing). Debug builds always run in process, unless `SPIDERRED_USE_SERVICE=1` is set, so a developer's build never talks to an installed service by accident. `GET /api/v1/health` says which mode answered.
- **The installer.** Per-machine (`installMode: perMachine`), so it asks for administrator rights once. It installs the service executable, registers and starts the service (`spiderred-service.exe install`), and copies the database of the old per-user install into `%ProgramData%\SpiderRed` once, when none is there yet. Uninstall stops and removes the service. Deleting the data stays the checkbox it was.
- **What only the service has.** The OS is not one big trait. `NetReader` (read the network) and `LanProbe` (ask the subnet) are always there. `DnsHost`, `SecretBox`, `ProgramBlocker` and `CallerCheck` exist only in the service, bundled with the block list download as `ServiceHost` inside `core::host::Host` (changed 2026-12-09). The backend inside the app gets `Host::in_process`, whose `service` is `None`, and every part that needs the service answers "needs the helper" from that, with no mode flag to keep in step. `/health` still reports `service` or `inProcess`, derived from it.
- **Where the code lives.** `spiderred-winnet` becomes the whole Windows layer: besides the network calls it wraps the service control calls and file permissions. The service dispatcher needs a macro that expands to `unsafe` code, so it sits in `winnet/src/ffi/` (ADR-012). `spiderred-service` stays free of `unsafe`.
- **Logging.** A service has no console. It writes `%ProgramData%\SpiderRed\logs\service.log` (moved to `service.log.old` when it passes 5 MB, at start and while running). The rules about what to log do not change.
- **New dependency.** `windows-service` (MIT OR Apache-2.0) for the dispatcher and for registering the service.

**Consequences.**

- One administrator prompt at install. The README says why.
- `endpoint.json` can be read by every user who is signed in at the PC, not only the one who installed. On a family PC that is the same household. The token still keeps web pages and remote sessions out. A program that runs as one of those users can read it, as ADR-019 says.
- Two backends exist only at different times: the service when it is installed, the in-process one when it is not. They use different databases, and the app never switches from one to the other because the service had a bad moment. If the service is uninstalled while the app runs, the app starts its own backend and keeps it until it quits.
- Other trace sessions: the service must stop a stale `SpiderRed` session left behind by a crash (ADR-021).

---

## ADR-021: Per-program traffic from ETW, read with the `windows` crate

**Status:** Accepted (2026-12-02). Amended by ADR-023: bytes are also counted per remote address, and website names may be saved with history.

**Context.** The Activity page lists connections but says nothing about how much data a program uses. Event Tracing for Windows (ETW) reports every TCP and UDP send and receive together with the process that owns it, and every DNS answer together with the process that asked. That fits the rules: it is an operating-system API (ADR-003), it sees this PC only, and it carries sizes and addresses but never packet contents.

**Decision.**

- **Providers.** `Microsoft-Windows-Kernel-Network` `{7DD42A49-5329-4832-8DFD-43D979153A88}` for bytes (events 10, 11, 26, 27, 42, 43, 58, 59: TCP and UDP, IPv4 and IPv6, sent and received). UDP is counted because QUIC (HTTP/3) runs on it. `Microsoft-Windows-DNS-Client` `{1C95126E-7EEA-49A9-A3FE-A378B03DDB4D}` (event 3008, "a lookup finished") for names: the process that asked, the name, and the addresses that came back.
- **One session.** A real-time trace session named `SpiderRed`, started by `spiderred-winnet` when the backend starts and stopped when it stops. A session left behind by a crash is stopped first. The session writes nothing to disk.
- **No ETW crate.** `ferrisetw` was evaluated and rejected: its last release is from June 2024, it describes itself as work in progress, parts of its property parsing end in `unimplemented!()`, and it pulls in an older `windows` crate. The release profile aborts on a panic, so one such event would end the whole backend. The code calls the Windows functions (`StartTraceW`, `EnableTraceEx2`, `OpenTraceW`, `ProcessTrace`, `ControlTraceW`) through the `windows` crate the project already uses, inside `winnet/src/ffi/` (ADR-012).
- **Parsing is pure and defensive.** The Windows layer copies the event number, version and payload bytes and hands them to `spiderred-core`, which reads them with bounds-checked fixed layouts. An event it does not know is skipped. The callback never panics and never allocates more than a map entry.
- **What is kept.** Only counts: bytes sent and received per process since the last reading, and a table from address to name for an hour (at most 10,000 addresses). Traffic between programs on this PC (loopback) is not counted. Nothing is stored on disk in M2. History is M3.
- **Names are a guess.** The table keeps the name seen most recently for an address. Several websites can share an address, an answer can carry addresses of other names, and encrypted DNS or a program's own resolver leave no lookup to see. The UI says "Internet" when it has no name and says that names are a guess when it shows one.
- **Who may start it.** Switching on Kernel-Network needs administrator rights (a member of "Performance Log Users" is turned away; checked on Windows 11). The service runs as `LocalSystem`, so it can. DNS-Client does not need elevation. The two providers are switched on one by one, so the in-process backend of a desktop app that is not elevated still gets names, and bytes per program are reported as unavailable.
- **Fail open.** If the session cannot start, traffic is reported as unavailable and nothing else changes. The UI says so calmly and says what to do.

**Consequences.**

- Numbers are for this PC only, and cover what the kernel reports as network use. Traffic that bypasses the normal stack is not seen.
- Per-program use needs the service. In the fallback mode the page shows connections without speeds.
- Another program may hold the provider with its own session. Providers can be enabled in several sessions at once, so SpiderRed does not interfere with it.
- A crash leaves the session running until the next start or until `logman stop SpiderRed -ets`. This is in the troubleshooting notes.

---

## ADR-022: History: rollups, retention and a size cap

**Status:** Accepted (2026-12-02). Closes the open decision "retention defaults" of the roadmap. Amended by ADR-026: history is kept as whole days. Amended by ADR-027: lookup counts per device are kept too.

**Context.** Until M3 SpiderRed only shows "now". Per-program speeds last six seconds, the router's speed lasts one reading, and who is online lives in memory. People want to see yesterday and last week. History must stay small, must not slow the app, and must be easy to delete (ground rules 4 and 5).

**Decision.**

- **What is kept.** Per bucket of time: (a) bytes for this PC, for the part of it that went to the internet, and for the whole home (router counters); (b) bytes per program and per website name (ADR-023); (c) how long each device was online; (d) how long SpiderRed itself ran, so that "not measured" is never shown as "nothing used". Not kept: addresses, ports, packet contents, individual connections.
- **Write-through rollups.** The monitor adds what it measures to an in-memory buffer, one minute at a time. Once a minute the buffer is written in one transaction as minute, hour and day rows, each added to what is there. There is no separate rollup job, so the three resolutions always agree.
- **Buckets.** Minutes start on the minute. Hours start on the hour and days at midnight of the PC's time zone (`jiff`, system zone, UTC when unknown), so "today" is today for the person at the PC. A day with a clock change is 23 or 25 hours long.
- **Retention.** Minute rows are kept 48 hours. Hour rows are kept 31 days, or as long as history is kept if that is shorter. Day rows are kept as long as the user chooses: 1 week, 1 month (the default), 3 months or 1 year. A shorter choice deletes older history at once. Upkeep runs at start, every hour, and when the choice changes.
- **Size cap.** History may grow the database to 100 MB of used pages. Above that the oldest day of history is deleted, repeatedly, until it fits. Devices and settings are never trimmed. A year of history is estimated at about 60 MB, so the cap is a guard and not a limit people reach.
- **Names.** Program and website names are stored once in a table and referenced by number. Per minute at most 100 programs and 200 websites are kept by name, the rest counts only in the totals. "Everything else" in the UI is the total minus the listed names.
- **Honest gaps.** Every row carries how long it was measured. A bucket with no measuring time is shown as "not measured".
- **Time gaps.** Time added per reading is capped at twice the reading interval, so a PC that slept for a night does not count as online or watched.
- **Fail open.** If a write fails, the buffer keeps up to an hour of minutes and tries again. Nothing else is affected. Upkeep errors are logged and tried again the next hour.
- **Delete.** `DELETE /api/v1/history` removes all history and compacts the file. Settings offers it with a confirmation.
- **Privacy.** History shows when people at home were online. The History page says so, and the README tells people to let the others at home know. Website names are kept on disk (see ADR-023, which amends ADR-021).

**Consequences.**

- The database grows with use: about 1.5 MB a month for a typical home, more with many programs. The cap and retention keep it bounded.
- Hour and day buckets depend on the time zone. If the user changes the zone, old buckets keep their old boundaries. That is accepted.
- Rows are added together, so a bug that writes a batch twice would double numbers. Every batch is written once, inside one transaction, and the buffer is emptied only when the write succeeded.

---

## ADR-023: Bytes per website, and website names on disk

**Status:** Accepted (2026-12-02). Amends ADR-021, which said that nothing is stored on disk and that names live in memory for an hour.

**Context.** The History page (ADR-022) should say which websites used the data, not only which programs. ADR-021 counts bytes per process only, and keeps the "address belongs to name" table in memory.

**Decision.**

- **Per address.** The trace session adds up bytes per process **and remote address** between two readings. The remote address is the destination of a send and the source of a receive, as the provider's manifest says. If that would name a local address while the other side is on the internet, the internet address is taken: a program talks to the website, never to itself. Loopback traffic is still left out. The code that reads the events stays in `spiderred-core`, pure and bounds-checked.
- **A limit.** At most 8 192 pairs of process and address are kept between two readings. A process that goes beyond it is counted under the address `0.0.0.0`, so totals stay right and memory stays small.
- **Names, not addresses.** The monitor turns an internet address into a website name with the lookup table of ADR-021 (an hour, memory only, a guess). History saves the **name** and the byte count, per minute, hour and day. It never saves the address. An address with no name counts for the program and for "the internet", not for any website.
- **On disk.** Website names now reach the disk, in the history tables. They are metadata about this PC's own programs, which ground rule 4 allows. The README says so plainly, and **Delete history** in Settings removes them. Retention follows ADR-022.
- **Honest labels.** The UI says names are a guess: several websites can share an address, and encrypted DNS or a program's own resolver leave no lookup to see.
- **No new rights, no new traffic.** The same session, the same two providers, the same elevation rules. Nothing leaves the PC.

**Consequences.**

- A reading holds more entries than before, but at most the limit.
- A CDN address shared by many websites is credited to the name seen last. Totals per program are exact, totals per website are an estimate.
- The elevated test `counts_the_bytes_this_test_moves` also checks that the remote address of the flow is the server the test talked to.

## ADR-024: Charts with shadcn chart and recharts

**Status:** Accepted (2026-12-02).

**Context.** The History page (ADR-022) shows how much data was used over a day, a week, a month or a year. Bars with axes, tooltips and a keyboard-friendly legend are a lot of code to write by hand. CLAUDE.md asks for approval before any new web dependency.

**Decision.**

- **One chart library.** The History page uses the shadcn `chart` component, which wraps `recharts` (MIT). The only new dependency is `recharts`, pinned in `web/package.json`. `components/ui/chart.tsx` is added with the shadcn CLI and never edited by hand.
- **Bars, not lines.** Each bucket is one bar. A bucket with no data stays empty, so "not measured" never looks like "zero use".
- **Never only a picture.** Every chart has a sentence next to it that says the same in words ("Downloaded 3.2 GB and uploaded 410 MB in the last 24 hours"). The chart keeps the recharts keyboard layer (`accessibilityLayer`), but the sentence carries the meaning. Colour is never the only signal: the legend names each series and the tooltip shows numbers. The two colours are at least 3:1 against the card.
- **Small lists stay plain.** Top programs, top websites and the device strips are plain elements with Tailwind classes. They need no chart library.
- **Loaded when needed.** The History route is code-split, so the chart code is only fetched when someone opens the page.
- **`react-is` is pinned.** recharts needs `react-is` to match React. The root `package.json` pins it to the React version with `overrides`, because bun reads overrides only at the workspace root.

**Consequences.**

- One more dependency tree to keep up to date. `cargo deny` does not cover the web side, so the lockfile is the record.
- Charts have no size in the test environment (jsdom), so tests check the text summaries and the labels, not the drawing.

---

## ADR-025: A directory of common programs and websites

**Status:** Accepted (2026-12-02). Amends ADR-022: what is kept now also includes what a program says about itself (see "Program files").

**Context.** SpiderRed names a program by its file name ("msedge", "MicrosoftEdgeUpdate", "svchost") and a website by the name a program looked up ("rr3---sn-abc.googlevideo.com"). That tells most people nothing. M4 adds plain explanations. Ground rule 6 forbids downloading a list while the app runs, and ADR-018 says what to check before bundling data.

**Decision.**

- **Data.** Three hand-written TSV files in `crates/core/data/`: `services.tsv` (id, category, maker, title, explanation), `programs.tsv` (file name to service) and `websites.tsv` (ending of a website name to service). The text is our own, under MIT OR Apache-2.0, built in with `include_str!`, edited by hand in commits and never downloaded. No third-party list is used.
- **Programs.** Found by exact lower-case file name. A file name that many programs share ("setup", "update", "launcher", ...) is never listed, and a test enforces it. The three special names (Windows system, Protected program, Unknown program) are matched by exact constant.
- **Websites.** Found by the longest known ending at a dot (`rr3---sn-abc.googlevideo.com` is `googlevideo.com`). Several names of one service share one service id, so History can add them together. There is no public suffix list: a name the directory does not know stays as it is.
- **Copy.** A title is at most 40 characters and an explanation at most 200 characters and two sentences, in plain words (CLAUDE.md section 9). Tests check the form: length, ending, fear words. A person checks the facts.
- **Honest.** A program is known by its file name only, and another program can use the same name. The UI says so.
- **Program files.** For a program that is not in the directory, the backend reads the description and the company name from the version resource of the program's file, in the neutral language, through Windows APIs only (ADR-003). The text is cleaned (control and direction characters removed, at most 64 characters) and never trusted. The UI shows it as "describes itself as ...", with no category and with the words "SpiderRed has not checked this". If one file name has different descriptions, none is shown. Descriptions are saved with history in a small table, only for programs that appear in it, and are pruned and deleted with it (ADR-022). They are never logged.
- **Where the code lives.** The lookup is pure and lives in `spiderred-core` (`directory`). Reading a file's version resource lives in `spiderred-winnet/src/ffi/` (ADR-012).

**Consequences.**

- The program grows by tens of kilobytes. The lists cover common names only and they age. Everything else stays plain.
- A sentence can be wrong or out of date. Wording stays cautious, and the lists are reviewed before a release.
- A description on disk is one more piece of metadata about this PC's programs. Ground rule 4 allows it, and **Delete history** removes it.

---

## ADR-026: Insights, the weekly report card and the weekly summary

**Status:** Accepted (2026-12-02). Amends ADR-022: history is kept as whole days (see "Whole days").

**Context.** M4 asks for an insights engine, report cards and a weekly digest, so that people hear what happened on their network without reading charts. The History page (ADR-022) already holds the numbers. What is missing is a small set of rules that turns them into a few plain sentences, a place to show them, and a way to tell people once a week if they want that.

**Decision.**

- **Rules, not scores.** Insights are pure functions in `spiderred-core` (`insights`). They read a week report and a few facts (settings, devices, whether traffic per program can be measured) and return at most five items. Every threshold is a named constant with a comment. There is no machine learning and nothing is learned about the user.
- **Two tones.** An item is either `news` (something that happened) or `tip` (something the user can do). There is no warning tone, and the words follow CLAUDE.md section 9: nothing is called a threat unless it is one. An item may link to one page of the app (Devices, Activity, History, Settings or Help), chosen from a fixed list so the link cannot point anywhere else.
- **Wording in Rust.** The sentences are built in core (`plain`: bytes, plurals, lists), so the report card and the notification say the same thing. `plain` mirrors `web/src/lib/format.ts` and a test keeps the two in step by example.
- **The week.** "This week" is the 7 whole local days before today. "The week before" is the 7 days before that. Today is not counted because it is not over. The two weeks are compared **per measured hour**, so a week when the PC was off is not "less data". A comparison is made only when both weeks were watched at least 2 days and this PC's traffic was measured in both. Otherwise the report says why: `notKept` (history is kept less than 14 days) or `tooLittleMeasured`. A percentage is never invented.
- **Whole days.** Hour and day rows are cut at midnight of the PC's time zone, `days` calendar days before today, not `days x 24 hours` before now. "Keep history for 1 week" now means seven full days and today. This amends the retention bullet of ADR-022 and is the only change to it. Minute rows still go after 48 hours, and hour rows after 31 days.
- **One endpoint.** `GET /api/v1/insights` answers `{ week, items }`. It only reads: day rows, the busiest names, devices and settings. The web app asks again when devices or history change and when settings are saved.
- **Where it shows.** The "Your week" card and the list "Worth a look" are at the top of the Overview. They have no menu item of their own.
- **Weekly summary.** A Windows notification with the same sentences, behind a switch in Settings that is **off by default**. When it is on:
  - it is sent at most once per week (a week starts on Monday, 00:00 local time), between 09:00 and 21:00 local time;
  - it is sent only while the desktop app is polling alerts (it asked in the last 10 seconds), because the desktop app is the one that shows the notification;
  - the week is marked as sent **before** the notification is pushed, so a restart cannot send it twice. A lost notification is accepted over a repeated one;
  - switching the setting on marks the current week, so the first summary comes the next Monday and not a minute later;
  - a week that SpiderRed watched less than a day is skipped and marked.
- **Nothing leaves the PC.** The summary is a local notification. There is no new listener and no new outbound call (ADR-011).

**Consequences.**

- Choosing a shorter time to keep history can delete up to one more day than before, and a longer choice keeps up to one more day. The change is small and the README says "whole days".
- With "1 week" there is no week before, so the card shows the week and says that the comparison needs 2 weeks of history. That is honest, and the Settings text says so.
- A rule can be wrong for someone. The wording stays cautious ("looks like", "about") and every item says what it is based on.
- The notification can be missed (the desktop app was not running that day). The same summary is always on the Overview.

---

## ADR-027: The DNS sensor

**Status:** Accepted (2026-12-03). Amends ADR-011 and ADR-015 (a listener and inbound TCP), ADR-022 (what history keeps) and ADR-023 (names on disk). Replaces "keep-awake" in the M5 roadmap by a warning.

**Context.** SpiderRed sees the name lookups of this PC (ADR-021) and no other device. A home has phones, TVs and consoles, and a lookup is the cheapest honest sign of what they talk to. If the PC is the home's name server, every device that uses it asks the PC first. The roadmap lists this as an opt-in, advanced feature (M5) because it puts the PC in the path of every lookup: a PC that sleeps, a router that cannot hand out a name server, or a bug would hurt the whole household. Ground rules 2 (fail open) and 6 (no new listener or outbound call without an ADR) apply.

**Decision.**

- **Opt-in.** A switch in Settings, **off by default**, with a set-up wizard. It never changes the router. The user does that by hand, and the wizard says how and how to undo it.
- **Only in the service.** The sensor runs in the Windows Service (ADR-020). The in-process backend of the desktop app runs as the user, would meet a firewall prompt, and could compete with the service for the port. Switching it on there answers 422 `needs-service`.
- **The listener.** UDP and TCP port 53 on this PC's **private IPv4 address** of the primary adapter, bound exclusively (`SO_EXCLUSIVEADDRUSE`). Never `0.0.0.0`, never IPv6, never loopback. It is rebound when the address changes and closed when the PC is offline or the sensor is switched off. If the port is taken, the sensor says so ("another program uses this port") and does nothing else.
- **Who may ask.** This PC and the other devices of its own private IPv4 subnet. Every other UDP source is dropped and every other TCP connection is closed, so the PC is never an open resolver. A name server this PC passes lookups to is refused too, because it asking back would be a loop.
- **A relay, not a resolver.** There is no cache and no re-resolving. The question is passed on and the answer comes back unchanged, byte for byte, except for the message id.
  - UDP: a new socket and a new random id (`getrandom`) per lookup, sent to the upstream's port 53. The answer is accepted only from that upstream, with the same id and the same question bytes.
  - TCP: one length-prefixed message at a time, to the upstream over TCP.
  - A lookup that is cut (TC bit) goes back as it is, so the device asks again over TCP.
- **Upstream.** The IPv4 name servers this PC is given, without this PC's own addresses, at most four. The first gets the lookup alone for 400 ms, then the next is asked as well, and so on. The first real answer wins, a "server failure" only counts when nobody else answers, and after 2 seconds the device gets "server failure" itself. If no server is left, the router. Nothing is configured and no public resolver is built in. These servers may be on the internet (a PC set to `1.1.1.1` passes the household's lookups there, as it passes its own now). The only data sent is the question the device asked.
- **Fail open.** If no upstream answers, the device gets "server failure" at once, never silence, so it moves to its backup name server. The same when 256 lookups wait, when one device has 32 waiting, or when 16 TCP connections are open. One device may keep four TCP connections open, and a fifth is closed. A broken packet is dropped. Nothing waits for the database or the UI.
- **Firewall.** Switching the sensor on adds two inbound rules ("SpiderRed name lookups", UDP and TCP port 53) for the service program, local subnet only, profiles Private and Domain. Switching it off removes them, and so does `spiderred-service uninstall`. If the rules cannot be added the sensor says so and stays off the network. A network marked Public is reported with a warning.
- **Self-test.** At start and every five minutes SpiderRed asks its own address for `spiderred-check.invalid` (a reserved name, RFC 6761, that no website uses). Any answer means the sensor works. These lookups are never counted.
- **What is kept.** Counts, nothing else.
  - Per hour and per day: lookups per device and website name. Per minute, at most 500 pairs of device and name; further pairs only count in the total. Reverse lookups (`*.arpa`), names without a dot and the self-test are not named.
  - Per minute, hour and day: how long the sensor ran and how many lookups it passed, so "not measured" is never shown as "no lookups".
  - Not kept: the time of a single lookup, the addresses that came back, which record type was asked, or anything from the answer.
  - Names are never logged. Logs hold counts only.
  - The rows follow the retention of ADR-022, are written with the same transaction, and **Delete history** removes them. A device is the one the live device list matches to the address that asked. An address that is no device only counts in the total.
- **Honest limits, shown as coverage.** SpiderRed says which online devices asked in the last 24 hours and which did not. A device that did not ask may use its own name server, may not have renewed its address since the router was changed, or sends lookups encrypted. A device that looks up a known encrypted-lookup name (a hand-written list, `crates/core/data/encrypted_dns.tsv`) is listed separately. An IPv6 name server on the PC is reported, because devices may ask it and skip the sensor. SpiderRed never claims to see everything.
- **No keep-awake.** The sensor does not stop Windows from sleeping. A power request would change how the PC behaves in a way people do not expect, and it is the opposite of "observe, do not change". Instead the health page warns when the PC has a battery or sleeps by itself, and says that devices use the backup name server while the PC sleeps. The wizard asks for a backup (the router) to be set next to this PC.
- **No new crate.** The relay is written by hand on `tokio` sockets over the DNS reader of ADR-015 and the `windows` crate features that are needed (firewall, power status). `hickory` was considered and left out: it re-resolves and rebuilds answers instead of relaying them, and it brings a large tree for a small job.
- **Where the code lives.** Rules and counting are pure and live in `spiderred-core` (`dns_sensor`, `lan::dns`). Opening the sockets, the firewall rules and the power facts live in `spiderred-winnet/src/ffi/` behind `DnsHost` (ADR-012). The relay task lives in `spiderred-server` and receives sockets from the source, so it can be tested on loopback with a fake upstream.

**Consequences.**

- While the sensor is on, the PC must stay on and awake for devices to use it. If it sleeps, they wait a few seconds and use the backup. The README says so, and the wizard asks for a backup.
- This is the most private data SpiderRed holds: which websites each device looked up. The page and the README tell people to let the household know, and the data is metadata only (ground rule 4).
- Port 53 may be taken (Windows Internet Connection Sharing, a hotspot, a virtual machine network). Then the sensor cannot start and says why.
- The router's own settings are the only way to send devices here. Many ISP routers lock this. The wizard says that this is common, and offers setting the name server on one device instead.
- The relay adds one hop to a lookup. On a home network that is a millisecond, and a lookup is rare compared with the traffic it starts.
- Elevated, on a real network, the sensor has not been run end to end by the author. The rules, the relay and the sockets on loopback are tested.

---

## ADR-028: Looking for new versions

**Status:** Accepted (2026-12-03). Amends ADR-011 (the first call the app itself makes to a server it names on the internet) and ADR-014 (the installer was "unsigned until M6": signing is now wired and waits for a certificate).

**Context.** M6 ships SpiderRed to people who did not build it. A monitor that runs as the system on many PCs must be able to get a security fix to them. Without an update path, people stay on the version they first installed. ADR-011 said that an updater needs its own ADR, and ground rule 6 forbids any new outbound call without one. The repository becomes public, so releases can be fetched without a login.

**Decision.**

- **Who asks.** Only the desktop app, as the signed-in user. The background service (LocalSystem) makes no call for this. Since 2026-12-09 it makes one other kind: it downloads the block lists (ADR-033).
- **What it asks.** One HTTPS `GET` of `https://github.com/JakubTuta/SpiderRed/releases/latest/download/latest.json`. That small file names the newest version, its notes, and where its installer is. GitHub forwards both requests to its own download servers. No other address is contacted. When the user presses **Install**, the installer named in that file is downloaded from the same releases.
- **When.** Two minutes after the app starts, then once every 24 hours while it runs, and when the user presses **Check now**. A failed check is silent and tried again the next day.
- **On by default, with a switch.** Settings has **Check for new versions**, on by default. If it is off, or if the setting cannot be read, the app makes no call by itself. **Check now** still works when it is off, because the user pressed it. Debug builds do not look by themselves unless `SPIDERRED_CHECK_UPDATES=1` is set, and `SPIDERRED_UPDATE_ENDPOINT` can point a debug build at a fake server on this PC.
- **What is sent.** An ordinary HTTPS request for a fixed address. The address holds no version and no identifier, and the app sends no cookies. GitHub sees the PC's internet address and the time, as for any download. Nothing about the PC, the network, the devices or the history is sent.
- **Never by itself.** A new version only produces one Windows notification per version and a card in Settings. Installing needs a click. The installer runs per machine, so Windows asks for administrator permission, as it did for the first install.
- **Trust.** Every installer is signed with a minisign key. The public key is part of the app (`tauri.conf.json`) and the app starts nothing whose signature does not verify against it. TLS is required. A version that is not newer than the running one is ignored, and the signature must name the version it was made for (`requireSignedVersion`), so an old installer cannot be passed off as a new one. The app also refuses an installer that is not on this project's GitHub releases. This is separate from the Windows code signature (Authenticode), which only decides what SmartScreen says.
- **The key is the root of trust.** The private key lives outside the repository (a GitHub secret, plus a backup held by the maintainer). If it is lost, installed copies cannot update and people must download the next version by hand, which carries a new public key.
- **An update keeps what the user chose.** The installer stops the service before it replaces the file, starts it again afterwards, and keeps the start-with-Windows entry (`hooks.nsh`). Settings and history live in `%ProgramData%\SpiderRed` and are not touched.
- **Fail open.** If the check, the download or the signature fails, nothing changes and the installed version keeps working.
- **What is kept.** In memory only: when the last check ran and which version it found. Nothing is written to the database, so **Delete history** has nothing to remove.
- **New dependency.** `tauri-plugin-updater` (MIT OR Apache-2.0) and what it brings in. `cargo deny check` still decides about licenses. If its tree needs one outside the allow list, that is a separate decision.

**Consequences.**

- The app is no longer silent on the network by default. The README and the welcome say so in plain words and say how to turn it off. The sentence "no phone home" is replaced by what is true.
- GitHub learns that some PC at an internet address asked about SpiderRed once a day. That is accepted and said.
- A compromised GitHub account alone cannot push an update, because the installer must also carry a signature from the private key. A compromised private key can.
- Until a code signing certificate exists, installers are unsigned and SmartScreen warns on a first install. The update path does not depend on that certificate.

---

## ADR-029: The data folder and the service are checked before they are trusted

**Status:** Accepted (2026-12-03). Amends ADR-020 (how the service prepares its folder and how the desktop app finds the service) and ADR-019 (where the token is sent). The part about `%ProgramData%` is superseded by ADR-037; the check of the listener before the token is sent stands.

**Context.** M6's review of the security design found two trust gaps on a PC with more than one account. They matter now that other people install the app.

- The service runs as `LocalSystem` and writes into `%ProgramData%\SpiderRed\`. Any user may create a folder in `%ProgramData%`. A user who creates `SpiderRed` (or `SpiderRed\logs`, as a junction to another place) before the install makes the service write and truncate files as the system through it, and stays the owner of the folder.
- The desktop app read `endpoint.json` and sent the token to whatever listened on that port. A user who plants a file of their own that points at a listener of their own could make another user's app show false data, and would receive the token the app sends along with every request.

**Decision.**

- **A folder the service did not make is not used as it is.** The service makes its folder in one step, with the permission list already on it (`CreateDirectoryW` with a security descriptor), so there is no moment when it is open. If the folder already exists, it is used only when all three hold: it is a real folder, it is not a link (junction or symbolic link, found by the reparse attribute, not by following it), and its owner is the system, the Administrators group, or the account the program runs as. Then the permission list is applied again as before.
- **Otherwise it is set aside.** A link is removed (the place it pointed at is not touched). Anything else is renamed to `<name>.untrusted-<time>` next to it, never opened, never deleted, and a fresh folder is made. The service logs one warning without names. If this fails three times in a row, the service does not start (it fails closed here, because the alternative is writing as the system into a place another user controls). The app still works in process (ADR-020, fail open for the user's internet, not for the folder).
- **The installer follows the same rule.** It copies the database of an old per-user install only when `%ProgramData%\SpiderRed` does not exist yet. It makes the folder itself, closes it with `icacls` (system and Administrators only), and copies only when that worked.
- **The app checks the service before it sends the token.** After reading `endpoint.json`, the app asks Windows which process listens on that loopback port and which process the `SpiderRed` service is. Only when they are the same process does the app send the token. If not, it ignores the file and starts its own backend inside the app (ADR-020).
- **Autostart survives an update.** The uninstaller step that removes the start-with-Windows entry is skipped when the uninstaller runs for an update.

**Consequences.**

- A planted folder cannot make the service write where another user chooses. It costs one renamed folder, which an administrator can look at and delete.
- Starting the service needs the listener check to find the service's process. If Windows cannot answer (for example the service has just restarted), the app does not use the service for that start and uses its own backend. This is the same fallback as before.
- Still accepted, as in ADR-019 and ADR-020: a program that runs as the signed-in user can read `endpoint.json` and so the token. The check above stops another account from pretending to be the service. It does not stop the user's own programs.
- The check compares process ids. A program running as an administrator could in principle listen from the service's process only by being it.

---

## ADR-030: Control is opt-in and reversible

**Status:** Accepted (2026-12-03). Replaces ground rule 1 ("Observe before control. Nothing blocks or changes network behavior before milestone M7") by a rule for M7 and after. Amends ADR-012 (the OS traits get three methods) and ADR-020 (who may change what).

**Context.** M0 to M6 only watch. M7 is the first milestone that changes what the network does: it stops a program on this PC (ADR-031) and it answers "no" to a name lookup (ADR-032). That is the point where SpiderRed can do harm. A wrong rule can cut a person off from the internet, from their updates or from their antivirus, and the person who made the rule may not be the person who is hurt. Ground rule 2 (fail open) must hold for every way a rule can go wrong: a bad rule, a crash, a pause that nobody ends.

**Decision.**

- **Control is opt-in.** Nothing is blocked until a Windows administrator makes a rule. With no rule, SpiderRed does exactly what it did before M7. Ground rule 1 now reads: *Control is opt-in and reversible. Nothing blocks or changes network behavior unless a Windows administrator asked for it. Every rule can be watched first, paused and undone.*
- **Only administrators change anything.** Every request that makes, changes or removes a rule, pauses blocking, undoes a change or updates a list needs the program that sent it to be a Windows administrator. The service finds the sender from the loopback connection itself (the address and port the request came from), looks up the process that owns that port, and reads the groups of its token. A member of the Administrators group passes, also when the group is only a "deny" entry in the token (an administrator who has not elevated). Everybody else, and anything that cannot be found out, is refused with 403 `needs-admin`. Reading is open to every signed-in account that can read the API at all (ADR-019, ADR-020). The refusal fails closed, and refusing never cuts anyone's internet.
- **The token is not the proof.** ADR-019's token proves that the sender is a program of the signed-in user. It does not say whether that user is an administrator, and the token can be read by every program of that user. The check above is a second, separate step.
- **Only in the service.** Rules are kept and applied by the Windows Service (ADR-020). The in-process backend of the app cannot block anything. Making a rule there answers 422 `needs-service`, and reading answers a status that says so. The page shows what to do.
- **Watch first.** Every rule can be made **watch only**: it counts what it would have done and does nothing. A person can look at the count for a day before they switch the rule to blocking. A rule can also be shown with a **preview** taken from the history SpiderRed already has ("this program used 4.2 GB last week", "this device asked for this name 61 times").
- **Pause.** Blocking can be paused for 15 minutes, for an hour or until somebody switches it on. A pause removes every block and every filter at once and keeps the rules. It is one click in the app and one item in the tray, and it needs administrator rights like every change.
- **Undo.** Every change to a rule is written to a list of the last 50 changes, each in plain words ("Blocked chrome."). The newest change that can be undone has an **Undo** button. Undo works on the newest change only, so a person never has to work out what an undo would do to later changes. Pauses are not undone: they have **Switch on**.
- **Timers and schedules.** A rule applies always, until a moment (one hour, until tomorrow, until a date), or on some days of the week between two times of day, also over midnight. A schedule uses the clock of this PC, so a rule for 22:00 stays at 22:00 when the clocks change. A rule that has run out stays in the list and does nothing.
- **Protected programs.** Programs that keep Windows and SpiderRed working are never blocked: those the directory files under Windows, security or updates, a fixed list (`svchost`, `lsass`, `csrss`, `winlogon`, `dwm`, Defender, Windows Update, SpiderRed's own programs, the web view the window uses), the three names that are not programs, and any file in the Windows folder or in SpiderRed's own folder. The answer is 422 `protected` with a plain explanation. A protected program that is named in a rule that was made some other way is skipped when the blocks are set.
- **Names that are never blocked.** Names that Windows and SpiderRed need to tell that the internet works, to set the clock, to update, and to download lists (`crates/core/data/never_block.tsv`), names without a dot, and reverse lookups. A rule that would block one is refused. A block list that names one is applied without it.
- **Caps.** 200 rules, 50 rules about programs, 8 website names per rule, 16 files per program name. A mistake stays small and the work of applying rules stays bounded.
- **Crash-loop guard.** The service writes a mark when it starts and removes it when it stops cleanly. If it finds the mark at the start, the last run ended without warning. Two such starts within ten minutes make blocking start **paused**, with a message in the list of changes and an alert, so a rule that brings the service down cannot do it again and again.
- **Fail open, every way.** Program blocks are held by a dynamic Windows session, so they end with the service, whatever ended it (ADR-031). The name filter lives in the service's memory and the name server relays unchanged when the filter cannot be built (ADR-032). A failure to set a block is shown ("Blocking is not working") and retried. It is never a reason to keep a half-done set of blocks.
- **Where the code lives.** The rules, their timing, protection, undo texts, the crash guard and the choice of files are pure and live in `spiderred-core::control`. The caller's rights, the list of program files and the blocks themselves are the methods of `CallerCheck`, `ProgramBlocker` (ADR-020), so a backend that has none answers "unknown", "nothing" and "cannot". `spiderred-server` never imports `spiderred-winnet`.

**Consequences.**

- A standard account on a shared PC sees the rules and cannot change them. That is the point, and the page says so in one sentence.
- Name matching for programs is a convenience, not security. A program renamed to something else escapes a rule by name. The page says so.
- A rule on a program name blocks every file that was seen with that name, and a file that was never seen is not blocked yet. SpiderRed learns files as programs use the network, so a program that is running is always known.
- The check for administrator rights depends on Windows' TCP table and on the sender being on this PC. If it cannot be done (the table changes between the request and the lookup), the request is refused and the person tries again.
- Not tried on a real PC by the author: the administrator check from the real window, the blocks on a real program, and the guard with a real crash. The pure parts and the server with a fake source are tested.

---

## ADR-031: Program blocks use the Windows Filtering Platform, in a dynamic session

**Status:** Accepted (2026-12-03). Amends ADR-003 (still no packet capture; this is policy, not capture), ADR-012 (`set_program_blocks`) and ADR-020 (what the service holds). `windows` gets two features: `Win32_NetworkManagement_WindowsFilteringPlatform` and `Win32_System_Rpc` (the call that opens the engine needs the second). No new crate.

**Context.** ADR-030 lets an administrator stop a program on this PC. Windows has three ways: the Windows Firewall rules (`INetFwPolicy2`, already used for the DNS sensor), the Windows Filtering Platform (WFP) that the firewall itself is built on, and a driver. A firewall rule is stored in the system and **stays when the service dies**. A crash, a kill or an uninstall that does not run would leave a program cut off with nothing left to undo it, which breaks ground rule 2 (fail open). A driver is out of scope (ADR-003).

**Decision.**

- **Dynamic session.** The service opens a WFP session with `FWPM_SESSION_FLAG_DYNAMIC` and adds its provider, its group (sublayer) and its filters to that session. When the session ends, Windows removes everything the session added. The session ends when the service stops, is killed, crashes, or is uninstalled, and when it is closed on purpose (an empty set of blocks closes it). Nothing is written to the system for good.
- **Four filters for each file.** Where Windows asks "may this program talk?": `ALE_AUTH_CONNECT` and `ALE_AUTH_RECV_ACCEPT`, each for IPv4 and IPv6. Each filter has action *block* and two conditions: the program (the application id Windows makes of the file's path, `FwpmGetAppIdFromFileName0`) and *not a connection that stays on this PC* (`FWP_CONDITION_FLAG_IS_LOOPBACK` must not be set), so the program's own helpers and SpiderRed's page keep working.
- **By file.** WFP knows files, not names. A rule on a program name covers every file that was seen with that name (ADR-030, at most 16). Files on another computer are not blocked.
- **One transaction.** A change removes old filters and adds new ones in one `FwpmTransactionBegin0` and `Commit0`. If anything fails, the transaction is aborted and the old blocks stay as they were. The Blocker shows "Blocking is not working" and tries again after a minute. A half-done set is never kept.
- **Protected files.** A file in the Windows folder or in the folder SpiderRed runs from is never sent to WFP, even when a rule names it (`path_is_protected`). The answer for it is "protected". A file that is gone is "missing", and one Windows cannot make an application id of is "failed".
- **Priority.** The group has the highest weight, so a block is asked first. A block is final unless another product holds a *hard* permit. Third-party firewalls and Windows security products can still override a block. The page says SpiderRed's blocks are best effort.
- **Rights.** Adding filters needs administrator rights, which the service has as `LocalSystem`. A shell without them gets `ERROR_ACCESS_DENIED` from the first call that changes anything, which the tests rely on.
- **Where it lives.** `crates/winnet/src/blocks.rs` plans the change in safe code over an `Engine` trait (tested with a fake). `ffi/wfp.rs` is the only place with `unsafe` calls. The engine lives in a `Mutex` in `WinNetSource`.

**Consequences.**

- Killing the service lifts every block at once, and the service starts again without them until the Blocker applies the rules (within seconds). After two unclean stops in ten minutes the guard starts it paused (ADR-030).
- A connection that is open when a rule starts is meant to be checked again by Windows, as it is for firewall rules. This has **not** been tried on a real PC by the author; the test in `crates/winnet/tests/wfp.rs` checks new connections only.
- A program started from a path SpiderRed has never seen is not blocked until it has used the network once (ADR-030).
- Counting what a watch-only rule would have blocked needs WFP net events, which need more rights and a subscription. It is not part of M7. A watch-only rule on a program shows what the program did over the last week (the preview) and blocks nothing.
- Not tried on a real PC by the author: the real block with the elevated test (it needs an elevated shell and the internet), the service holding the session under its own account (it has `SeChangeNotifyPrivilege` and no more), and a third-party firewall on top.

---

## ADR-032: The name server says "no" to a blocked website

**Status:** Accepted (2026-12-03). Amends ADR-027 (the relay no longer passes on every lookup unchanged) and ADR-011 (it adds no listener and no call). Counting what a rule did does not touch the history of ADR-022.

**Context.** Since ADR-027 the PC can be the home's name server, and every device that uses it asks it for each website it talks to. That is the one place where SpiderRed can stop a phone or a TV without touching the router: answer the question with "nothing here". ADR-030 sets the rails for any change to what the network does. This ADR says how the name server applies a rule about websites, and what it keeps.

**Decision.**

- **Only where the sensor already is.** The filter runs in the relay of the DNS sensor, in the Windows Service (ADR-020, ADR-027). With the sensor off, or on a device that uses another name server, nothing is filtered, and the page says so. The in-process backend filters nothing.
- **A rule about websites** has names (up to 8), a scope (the whole home, or one device), an action (block or allow), a mode (watch only or on) and a timing (ADR-030). A name covers itself and every name below it. Names are compared in lower case without the dot at the end.
- **Who asks.** The device is found from the address of the lookup, with the same table that names devices in the lookups page. An address that belongs to no device only meets rules for the whole home and block lists.
- **Order of the verdict.** The first line that matches decides.
  1. A name that is never blocked (ADR-030): relay.
  2. An allow rule for this device, then for the whole home: relay.
  3. A block rule for this device, then for the whole home: block.
  4. A block list: block. A list can have exceptions (`@@` lines); an exception frees a name from that list and from no other rule or list.
  5. Everything else: relay.
- **Watch only.** A rule or a list that is only watched does not change the answer. If nothing else blocks the lookup, each watched rule or list that matches counts one "would have blocked". A watched allow rule does nothing and counts nothing.
- **The blocked answer.** `A` gets `0.0.0.0` and `AAAA` gets `::`, with a time to live of 60 seconds, so a mistake is gone a minute after it is undone. Every other type (the `HTTPS` record of a browser, `MX`, `TXT`) gets "no such record" with no answer. This is the answer that every hosts-style list expects. It is not `NXDOMAIN`, because some programs react to that by trying a backup name server or by showing an error that looks like a broken internet.
- **Nothing waits for the filter.** The verdict is a lookup in memory: a few binary searches on sorted names. A blocked lookup is answered at once, takes no place in the queue of waiting lookups (ADR-027) and never reaches an upstream name server. It still counts as a lookup of the device and the name, like any other, so the lookups page shows what was asked.
- **Pause and the guard.** Pausing blocking, and the start of the service after the crash guard has stopped it (ADR-030), replace the filter by an empty one. Everything is relayed as before.
- **Fail open.** The filter is a snapshot that the Blocker builds and swaps in whole through a channel. The relay never waits for it and never builds it. If an answer for a blocked name cannot be built, the lookup is relayed unchanged. A filter that cannot be built is not swapped in, and the old one stays.
- **What is counted.** For each rule and each list: how many lookups it blocked and how many it would have blocked, since it was made or loaded. The counts live in memory and are written to the database once a minute and when the service stops. Nothing says which name, which device or when. That keeps what ADR-027 keeps and no more. The numbers are shown next to the rule so a person can judge a watch-only rule after a day.
- **Honest limits.** A device that uses its own name server, encrypted name lookups (ADR-027 lists the known ones), a program that connects to a fixed address, or a phone that changed its address for privacy is not stopped. The page says "blocks names for devices that ask this PC", never "blocks the internet". A blocked name does not hide what a device did before.
- **No new crate, no new listener.** The set of names is a sorted block of text with offsets (about 25 bytes a name). The answer is written by hand beside `servfail_for`.
- **Where the code lives.** `spiderred-core::filter` (the set, the filter, the verdict, the count) and `lan::dns::blocked_answer` are pure. The relay holds the snapshot, the Blocker builds it from the rules and the lists.

**Consequences.**

- A blocked name is answered in microseconds, and a lookup that is not blocked costs one binary search per label of its name.
- A set of 400,000 names takes about 10 MB. The limit of lists (ADR-033) keeps it there.
- Browsers and apps that cache `0.0.0.0` keep it for 60 seconds at most.
- Not tried on a real router or phone by the author. The pure parts and the relay against a fake upstream on this PC are tested.

---

## ADR-033: Block lists are downloaded by the service

**Status:** Accepted (2026-12-03), changed 2026-12-09. Amends ADR-011 and ADR-028 (a second kind of outbound call, to the addresses of the lists) and ADR-018 (data that is not bundled). First version: the desktop app downloaded and uploaded the text to the service. Now the service downloads it itself, through WinHTTP, so no new dependency is needed.

**Context.** Rules about websites (ADR-032) are made by hand. Nobody writes 80,000 names by hand, and well-known lists of ad and tracker names exist for exactly this. They are text files that other people keep up to date. Using them needs three decisions: who downloads them, which lists, and what their licenses allow.

**Decision.**

- **Only the service downloads, and only the lists in the catalog.** The app makes no download for lists. The first version let the app download and upload, which meant lists refreshed only while a Windows administrator had the app open, and the service parsed the untrusted text anyway, so the split bought no safety. The catalog is a fixed list in `spiderred-core::blocklists` with three entries: StevenBlack unified hosts (MIT), HaGeZi Multi Light (GPL-3.0) and the AdGuard DNS filter (GPL-3.0). Each has a fixed `https` address. The service contacts no other address, and a person cannot enter an address of their own in this version. A request to the API never carries an address.
- **Opt-in, one list at a time.** A list is off until a person switches it on on the Blocking page. Nothing is downloaded for a list that is off. A list can be **watched first**, like a rule: it counts what it would have blocked and blocks nothing.
- **When.** One minute after the service starts, then every six hours, a list that is on and has no copy or a copy older than 7 days is downloaded. A list that is switched on is looked at within a minute. **Update now** (`POST /api/v1/block-lists/refresh`, 202, administrator only) downloads every list that is on at once. A failed download is tried again six hours later and changes nothing. The service keeps the last good copy, so an offline PC loses no list, and no app or signed-in person is needed. A copy older than 30 days is shown as old and still used.
- **How.** WinHTTP through `spiderred-winnet` (the `HttpsFetch` trait of `spiderred-core`, so the server crate stays OS-neutral and tests use a fake). HTTPS only, no redirects, no cookies, no credentials (also none for a proxy), the proxy settings of Windows, 60 seconds for the whole download, and the body is read in pieces and refused as soon as it passes 16 MiB. What is sent is an ordinary request for a fixed address. Nothing about the PC, the network, the devices or the rules is sent. The list host sees this PC's internet address and the time, as for any download.
- **No upload.** The route that took the text from the app (`text/plain`) is gone, and with it the one body of the API that was not JSON.
- **Strict reading.** The service reads the text with `blocklists::parse`: hosts lines, plain names and the simplest ad blocker rules (`||name^`, `@@||name^`). Everything else is skipped and counted. A text over 16 MiB, over 1,000,000 lines or over 400,000 names, or one that is mostly not names (a web page, an error message), is **refused whole**, never cut, and the old copy stays. A list that does not parse never replaces one that does.
- **Hosts lines name one host (added 2026-12-09).** `0.0.0.0 ads.example.com` blocks `ads.example.com` only, as a hosts file does. Plain names, `*.name`, `.name` and `||name^` block the name and every name below it. A name that many owners share (`com`, `co.uk`, from the bundled ICANN public suffix list, MPL-2.0 data refreshed by `bun run data:psl`) is skipped, in lists and in website rules, because blocking it would block a whole country or company.
- **What is kept.** The cleaned names, one a line, in `<data folder>/blocklists/<id>.<ms>.txt` (named after the time the copy arrived, never overwritten, the row says which one is current), and a row with the list's state: on or off, watch only, when it was updated, how many names, how many lookups it blocked and would have blocked. The names stay out of SQLite, so the history limit of ADR-022 stays honest. **Delete history** does not remove a list, because a list is not history.
- **Memory.** A list is a `NameSet` (ADR-032): about 25 bytes a name. The three lists together take about 9 MB, and 400,000 names about 10 MB.
- **Never block what a list needs.** The addresses the lists come from are on the never-blocked list (ADR-030), so no rule and no list can cut SpiderRed off from its own lists.
- **License.** The two GPL lists are **data that a person asks the app to download to their own PC**, not code that SpiderRed contains or is linked with. SpiderRed does not bundle them, does not store them in the repository or in the installer, and does not pass them on. The page shows each list's license and a link to the people who make it, and the page says that a list belongs to its authors. This is the reasoning of the author, not legal advice. A person or a company that is unsure should leave those lists off. The StevenBlack list is under MIT and joins lists of other people, which the page says.
- **Why not bundle.** A bundled list is out of date the day after the release, and bundling GPL text in an installer is a question of license that downloading is not.
- **Why not custom addresses.** A free address in a setting is an open door for the app to call any server, which ground rule 6 forbids without an ADR. Custom lists are in the parking lot of the roadmap, with their own ADR.
- **No new dependency.** The windows crate gets the `Win32_Networking_WinHttp` feature.
- **Where the code lives.** The catalog and the reader are pure and live in `spiderred-core::blocklists`. The files and the state are in `spiderred-store`. The schedule, the check of each answer and the swap of a new list into the filter are in `spiderred-server` (`list_fetcher.rs`). The download itself is in `spiderred-winnet` (`https.rs`).

**Consequences.**

- Lists work with the background helper and the home name server on. The app does not have to be open and nobody has to be an administrator for a list to stay fresh. Each missing part is said in plain words on the page.
- A list can block something a person wants. A rule that always allows the name wins over a list (ADR-032), and a list can be watched first.
- Not tried by the author against a real router or phone. The WinHTTP download is tested against a local server (size limit, redirect, plain HTTP, no answer) and against the real internet in elevated runs. If an address changes, the list shows "could not update" and keeps its last copy.

---

## ADR-034: A rule can block the whole internet of one device, through the name server

**Status:** Accepted (2026-12-04). Amends ADR-030 (a third kind of subject) and ADR-032 (the filter has a rule that covers every name). Ground rule 2 is unchanged.

**Context.** People want to say "the tablet is off after ten" without knowing which websites it uses. Every router brand has its own way to do that, many routers have none, and the router of an internet provider often cannot be reached at all. A block set in the router would also stay when SpiderRed stops, which breaks ground rule 2 (fail open). The home name server (ADR-027) already sits in the path of every device that uses it, and ADR-032 already answers "no" for a name.

**Decision.**

- **A new subject.** `RuleSubject::Device { deviceId }` blocks every name that the device asks this PC for. It has the same action (block only), mode (watch only or on) and timing (always, until, weekly) as every rule, so **watch first, pause, undo and the crash guard work with no new code** (ADR-030).
- **How it is applied.** The Blocker turns the rule into a `NameRule` for that device that covers every name (`NameSet::everything`). The verdict order of ADR-032 is unchanged, so an **allow rule for a name or a website still wins**, and **a name that is never blocked** (time, Windows Update, SpiderRed's own addresses, connectivity checks) is still answered. A device rule gets the credit before a rule for the whole home and before a list.
- **Refusals.** The router (that would cut the whole home) and this PC (that would cut SpiderRed) are refused with 422 `protected`. An unknown device, a device that has a rule already, and "allow" for a device are 422 `invalid-rule`. At most 50 device rules.
- **One device, one rule.** A device keeps one rule. When two devices are combined into one ("Same device as…"), the rules of the absorbed device move to the kept one, a second device rule of the kept device is dropped, and the change is written to the list, **cannot be undone**, and **needs a Windows administrator** (it changes what is blocked). Combining devices that have no rule stays open to everybody.
- **Honest limits.** The block is a name-server block. It does not stop an app that is already open and has an address, an answer the device remembers, a device with its own name server or encrypted name lookups, or a phone that uses a new private hardware address (it is a new device until combined). The dialog and the page say so, and say "this device does not ask this PC for names, so the block does nothing yet" when SpiderRed can see that.
- **What is not done.** SpiderRed does not write to the router. A block at the router (a MAC filter, a parental-control rule) survives a crash, and so needs its own ADR with a way to keep ground rule 2. It stays in the parking lot of the roadmap.
- **Preview.** `GET /api/v1/rules/preview?deviceId=` says how often the device asked for any website in the last week and on how many days, or that SpiderRed cannot say because the name server was not listening.

**Consequences.**

- It works with any router, as long as the device asks this PC for names. Setting that up by hand on a device is explained in the setup of the Name lookups page.
- A schedule such as "every night from 22:00 to 06:00" covers the bedtime case.
- Not tried by the author on a real phone or tablet, only on this PC with a fake name server and a fake network.

---

## ADR-035: A router connector reads the list of devices, and only reads

**Status:** Accepted (2026-12-04). Amends ADR-017 (a TCP exchange to the router with a password, with a larger limit), ADR-020 (the service keeps one secret) and CLAUDE.md section 6 (a field that is written and never returned). Ground rule 2 is unchanged: a connector never writes to the router.

**Context.** The neighbor table of the PC lists the devices this PC has talked to. A router knows more: every device that asked for an address, even a phone this PC never reached, with its name, whether it is on a cable or on Wi-Fi, and the signal. Each make of router has its own interface for it. Many routers have none that a PC may use. The router of the author (a Halny HL-4BX3V-F managed by the internet provider) answers only name lookups from the home network, so for that home a connector can do nothing. A connector therefore has to be an extra that makes the Devices page better where it works, and never something the rest depends on. Blocking a device does not use it (ADR-034).

**Decision.**

- **Read-only, `GET` only.** A connector asks one page for the list of devices. It never changes a setting of the router, never reboots it, never reads another page. Blocking at the router stays in the parking lot of the roadmap: it would survive a crash of SpiderRed and needs its own ADR about ground rule 2.
- **One connector in this version: Halny REST API v2.** `GET http://<router>:48626/api/v2/lan_hosts_info` with HTTP Basic, user `apiuser` by default. It was written from the public documents of the maker. **It was not tried on a real Halny.** The reader is tested with a list that has the shape of the documented example, and the page says "not tried" in the docs. Adding a kind of router means one variant of `ConnectorKind`, one module in `spiderred-core::router`, one fixture and a line in each function of `router.rs`.
- **Only the service, only the router, only when it is that router.** A request goes out only from the Windows Service (the in-process backend answers 422 `needs-service`), only to the current default gateway, and only while the hardware address of that gateway in the neighbor table equals the hardware address that was saved when the router was connected. If the network changed, or somebody answers as the router, the state is "another router" and nothing is sent, so the password never goes to another network's router. The address is checked by `discovery::allowed_tcp_target` like every TCP exchange (ADR-017).
- **Careful with the password of the router.**
  - One try per press of **Connect**. A `401` or `403` stops the reading until somebody connects again, so the router does not lock the account.
  - Three other failures in a row park the reading for ten minutes.
  - One read a minute, 5 seconds at most, 256 KB at most.
  - **No answer body is ever logged.** Other pages of a router's API carry the Wi-Fi password and the internet password, and a bad answer must not put them in a file.
- **The password is a write-only secret.** `POST /api/v1/router/connect` takes it, tries it once against the router, and saves it only when the router accepted it. No endpoint returns it, no log has it, and `Debug` of the request hides it. It is stored encrypted with the Windows data protection (DPAPI) as the service account, without the machine flag, so only that account can decrypt it, inside the data folder that only the system and administrators can read (ADR-029). A copy of the database or of the folder is not enough. This needs the `windows` crate feature `Win32_Security_Cryptography` and no new crate.
- **Said plainly.** Basic authentication over plain `http` can be read by other devices on the home network. The page and SECURITY.md say so. A connector that offers `https` would pin the certificate it saw when it was connected (the `native-tls` crate that is in the lockfile is approved for that).
- **What the list is used for.** Each entry is a sighting (a hardware address with its address, so a device this PC never reached still appears), a hint with the source `router` (its name, ranked after mDNS), and a live `link` on the device: by a cable or Wi-Fi, the band and the signal. None of it is kept as history.
- **Who may.** Reading the state is open. Connecting and forgetting need a Windows administrator (ADR-030).

**Consequences.**

- Most homes will not use it: many routers have no API on the home network, and the one that exists is Halny's. It is the frame for the next connectors (FRITZ!Box, MikroTik, OpenWrt, TP-Link, Orange Funbox, Netgear, ASUS in the parking lot of the roadmap), each with its own fixture.
- A wrong guess of the usual password costs one refused try, and the page says what happened.
- The author could not try it. A person with a Halny that answers on the API port is asked to report what happens.

---

## ADR-037: The data lives in the install folder, and the install folder is closed

**Status:** Accepted (2026-12-09). Supersedes the `%ProgramData%` folder of ADR-029 and the data and log paths of ADR-020. Amends ADR-020 (the installer).

**Context.**

- The service ran as `LocalSystem` with its data in `%ProgramData%\SpiderRed`, where every user may make folders. ADR-029 added code to survive a squatted folder.
- The installer never set permissions on the install folder. `Program Files` is closed to standard users, but the wizard lets the person pick any folder. A folder on a data drive inherits "Authenticated Users: Modify" from the drive root, so any account could replace `spiderred-service.exe`, which runs as the system. Seen on a real install in `D:\SpiderRed`: a basic-user token (`runas /trustlevel:0x20000`) wrote a file there.
- The person asked for everything to live in the folder chosen in the wizard.

**Decision.**

- **The installer closes the install folder before it copies a file** (`NSIS_HOOK_PREINSTALL`). Owner: Administrators. Protected DACL: SYSTEM and Administrators full control, Users read and run, all inherited. Entries already inside get the same (`icacls /reset /T /C /L`, which does not follow links), except `data`. SIDs, not names, so it works in every Windows language.
- **Only an empty folder or an earlier SpiderRed is taken.** A folder with other files aborts the install before anything is changed, because the reset would change who may use those files.
- **The installer hands everything to the Administrators once more after copying** (`icacls /setowner`, before the service is installed). Files the installer makes belong to the account that runs it, and an owner can always rewrite the permission list, so the start check below would be right to refuse them. Found by the installer test, in which the service did not start.
- **All data is in `<install folder>\data\`:** database, logs, block list copies, `endpoint.json`. `data` is SYSTEM and Administrators only. `endpoint.json` also grants read to interactive users; they reach it without rights on `data` through the bypass-traverse privilege, as before.
- **Service and desktop find it as `data` beside their own executable** (`spiderred_server::data_dir_beside`). No registry value or environment variable.
- **The service checks the lock at every start, and `install` checks it too.** The folder and `spiderred-service.exe` must be owned by SYSTEM, Administrators or TrustedInstaller, and no other account may hold a right that changes them (write, append, delete, change permissions, take ownership). The DACL is read as SDDL text and parsed in safe Rust (`winnet::files::check_install_is_locked`); a right it cannot read counts as a right to change. The check fails closed. Debug builds, which are never shipped, skip it so that `cargo build` plus `install` still works for a developer.
- **Data of earlier versions moves in once.** `spiderred-service.exe move-data <folder>` moves the database, its write-ahead files and the list copies from `%ProgramData%\SpiderRed`, and from the `data` folder of the previous install when the folder changed. It copies under a temporary name, renames with the database last, and cleans the old folder afterwards. It does nothing when the new data already has a database, or when the source is not a real folder owned by a trusted account (any user may have made a folder in `%ProgramData%`). The installer runs it after copying files and before the service starts.
- **Update keeps `data`; uninstall removes it only when "Delete the application data" is ticked.** The template removes `$INSTDIR` non-recursively, so `data` survives an update. The hook removes it, and then the folder, when asked.
- **The squatting code of ADR-029 shrinks.** The owner check stays for the folder the service finds, a link is removed and replaced, and anything else is refused. The `.untrusted-<time>` rename is gone: nothing but an administrator can put a folder inside a closed install folder.
- **The in-process backend keeps its database in `%LOCALAPPDATA%`** (desktop fallback, `bun run dev`). A standard user cannot write to the install folder.

**Consequences.**

- The privilege escalation is closed for every install folder, not only `Program Files`. `bun run smoke:install` checks it with a standard-user token, in a folder on a data drive.
- A person who picks a folder with other files gets a message and picks another.
- Moving the install folder moves the data with it. The installer then removes the program files it had put in the old folder, because the registry no longer points there and nothing could uninstall them. The old folder goes too unless something else is inside.
- Starting the service from a folder that someone later opened up fails with exit code 1 and a line in no log (the folder is not trusted for a log either). The installer reports the same problem at install time.
- The copy of the per-user database of the first M2 builds is dropped: it was never released.

---

## ADR-039: "Search my network" is on for a new install

**Status:** Accepted (2026-12-10). Amends ADR-015 (the switch was off by default).

**Context.** Finding every device is what people install SpiderRed for. With the switch off, Devices lists only what this PC has talked to, and the first thing a new person sees is a half-empty list and a hint. A sweep is about 250 small ARP packets every 5 minutes inside the person's own subnet (ADR-015), and it runs only on the remembered home network.

**Decision.**

- **A new install has the switch on.** Migration `0018_search_on_by_default.sql` turns it on when the database has no device yet. An install that has run before always has one (this PC), so it keeps what its person chose.
- **The welcome shows it first, already on,** with the words that it is on from the start and can be turned off there. Devices shows a button to turn it on whenever it is off.
- **The fallback stays off.** `Settings::default()` is what the server uses when it cannot read its settings, and that stays off: fail open (ground rule 2).
- **Consent.** The first sweep can start before the person reads the welcome. What keeps it to the right place is the home network check (ADR-015): nothing is searched on a second router until the person says it is theirs. The installer and the README say SpiderRed is for your own network.

**Consequences.**

- A new person sees all devices within a few minutes, without a visit to Settings.
- A PC installed on a network that is not the person's own would be searched once, as the home network, before the welcome. The installer text is the only warning before that.
